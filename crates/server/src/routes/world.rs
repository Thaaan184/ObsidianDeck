use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::AppState;
use crate::alerts::{AlertLevel, notify_panel_event};
use crate::audit::record_audit;
use crate::auth::middleware::{AuthUser, extract_client_ip};
use crate::auth::rbac::ServerPermission;
use crate::error::{AppError, AppResult};
use crate::minecraft::backups::{create_server_backup, server_data_dir};
use crate::minecraft::content::safe_join_relative;
use crate::routes::properties::{apply_property_updates, parse_java_properties};
use crate::routes::servers::{require_server_perm, resolve_server_permissions};

const MAX_WORLD_ZIP_BYTES: usize = 2 * 1024 * 1024 * 1024; // 2 GiB

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(get_world_info))
        .route("/reset", post(reset_world))
        .route(
            "/upload",
            post(upload_world_zip).layer(DefaultBodyLimit::max(MAX_WORLD_ZIP_BYTES)),
        )
}

#[derive(Serialize)]
struct WorldInfoResponse {
    level_name: String,
    seed: String,
    level_type: String,
    world_exists: bool,
    nether_exists: bool,
    end_exists: bool,
    world_size_bytes: u64,
}

fn sanitize_level_name(raw: Option<&str>) -> String {
    let trimmed = raw.unwrap_or("world").trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed == "."
    {
        "world".to_string()
    } else {
        trimmed.to_string()
    }
}

fn read_server_properties_map(server_dir: &Path) -> (String, HashMap<String, String>) {
    let props_path = server_dir.join("server.properties");
    if !props_path.exists() {
        return ("#Minecraft server properties\n".to_string(), HashMap::new());
    }
    let raw = fs::read_to_string(&props_path).unwrap_or_default();
    let parsed: HashMap<String, String> = parse_java_properties(&raw).into_iter().collect();
    (raw, parsed)
}

fn dir_size_bytes(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&p) {
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    total = total.saturating_add(dir_size_bytes(&p));
                } else if meta.is_file() {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    total
}

fn remove_world_directories(server_dir: &Path, level_name: &str) -> AppResult<()> {
    for suffix in ["", "_nether", "_the_end"] {
        let rel = format!("{level_name}{suffix}");
        let target = safe_join_relative(server_dir, &rel)?;
        if target.exists() {
            fs::remove_dir_all(&target)?;
        }
    }
    Ok(())
}

async fn stop_server_if_needed(
    state: &AppState,
    server_id: &str,
    container_id: Option<&str>,
    sleep_proxy_cid: Option<&str>,
) {
    crate::minecraft::sleep::cleanup_sleep_proxy(state, server_id, sleep_proxy_cid).await;
    if let Some(cid) = container_id {
        let _ = state.runtime.stop_server(cid).await;
    }
    let _ = sqlx::query(
        "UPDATE servers SET status = 'stopped', sleep_proxy_container_id = NULL, updated_at = ? WHERE id = ?",
    )
    .bind(Utc::now().to_rfc3339())
    .bind(server_id)
    .execute(&state.db)
    .await;
}

async fn get_world_info(
    State(state): State<AppState>,
    auth_user: AuthUser,
    AxumPath(id): AxumPath<String>,
) -> AppResult<Json<serde_json::Value>> {
    let perms = resolve_server_permissions(&state, &auth_user, &id).await?;
    let needed = if perms.contains(&ServerPermission::ConfigEdit) {
        ServerPermission::ConfigEdit
    } else {
        ServerPermission::FilesRead
    };
    let server = require_server_perm(&state, &auth_user, &id, needed).await?;
    let server_dir = server_data_dir(&state.config, &server.id);

    let (_, props) = read_server_properties_map(&server_dir);
    let level_name = sanitize_level_name(props.get("level-name").map(String::as_str));
    let seed = props.get("level-seed").cloned().unwrap_or_default();
    let level_type = props
        .get("level-type")
        .cloned()
        .unwrap_or_else(|| "minecraft:normal".to_string());

    let world_dir = safe_join_relative(&server_dir, &level_name)?;
    let nether_dir = safe_join_relative(&server_dir, &format!("{level_name}_nether"))?;
    let end_dir = safe_join_relative(&server_dir, &format!("{level_name}_the_end"))?;

    let world_exists = world_dir.exists();
    let nether_exists = nether_dir.exists();
    let end_exists = end_dir.exists();
    let world_size_bytes = tokio::task::spawn_blocking(move || {
        dir_size_bytes(&world_dir)
            .saturating_add(dir_size_bytes(&nether_dir))
            .saturating_add(dir_size_bytes(&end_dir))
    })
    .await
    .unwrap_or(0);

    Ok(Json(serde_json::json!({
        "world": WorldInfoResponse {
            level_name,
            seed,
            level_type,
            world_exists,
            nether_exists,
            end_exists,
            world_size_bytes,
        }
    })))
}

#[derive(Deserialize)]
struct ResetWorldRequest {
    #[serde(default)]
    seed: String,
    level_type: Option<String>,
    #[serde(default = "default_true")]
    create_backup_first: bool,
}

fn default_true() -> bool {
    true
}

async fn reset_world(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<ResetWorldRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::ConfigEdit).await?;
    let server_dir = server_data_dir(&state.config, &server.id);

    if payload.create_backup_first && server_dir.exists() {
        let _ = create_server_backup(
            &state,
            &server.id,
            &server.name,
            Some(format!("Pre-Reset {}", Utc::now().format("%Y-%m-%d %H:%M"))),
            false,
            Some(&auth_user.id),
        )
        .await?;
    }

    stop_server_if_needed(
        &state,
        &server.id,
        server.container_id.as_deref(),
        server.sleep_proxy_container_id.as_deref(),
    )
    .await;

    let (existing_raw, props) = read_server_properties_map(&server_dir);
    let level_name = sanitize_level_name(props.get("level-name").map(String::as_str));

    let dir_clone = server_dir.clone();
    let level_clone = level_name.clone();
    tokio::task::spawn_blocking(move || remove_world_directories(&dir_clone, &level_clone))
        .await
        .map_err(|e| AppError::Internal(format!("world reset task panicked: {e}")))??;

    let clean_seed = payload.seed.trim().replace(['\r', '\n'], "");
    let mut updates = HashMap::new();
    updates.insert("level-seed".to_string(), clean_seed.clone());
    if let Some(lt) = payload.level_type {
        let clean_lt = lt.trim().replace(['\r', '\n'], "");
        if !clean_lt.is_empty() {
            updates.insert("level-type".to_string(), clean_lt);
        }
    }

    fs::create_dir_all(&server_dir)?;
    let updated_props = apply_property_updates(&existing_raw, &updates);
    let props_path = server_dir.join("server.properties");
    let tmp_path = props_path.with_extension("properties.tmp");
    tokio::fs::write(&tmp_path, updated_props.as_bytes()).await?;
    tokio::fs::rename(&tmp_path, &props_path).await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.world_reset",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({
            "level_name": level_name,
            "seed": clean_seed,
            "backup_created": payload.create_backup_first,
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    if auth_user.role != crate::auth::rbac::Role::Owner {
        notify_panel_event(
            &state,
            AlertLevel::Warning,
            format!("World Reset: {}", server.name),
            format!(
                "World `{}` was reset by `{}` (seed: {}).",
                level_name,
                auth_user.username,
                if clean_seed.is_empty() {
                    "random"
                } else {
                    &clean_seed
                }
            ),
            vec![],
        );
    }

    Ok(Json(serde_json::json!({
        "ok": true,
        "level_name": level_name,
        "seed": clean_seed,
        "message": "World reset cleanly. Start the server to generate the new world."
    })))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ZipWorldLayout {
    RootToLevel,
    StripSingleFolder(String),
    MultiDimToServerRoot,
}

fn validate_zip_entry_rel(raw: &str) -> AppResult<String> {
    let normalized = raw.replace('\\', "/");
    let trimmed = normalized.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "." {
        return Ok(String::new());
    }
    if trimmed.starts_with('/') || trimmed.contains('\0') {
        return Err(AppError::BadRequest(format!(
            "Unsafe path inside world zip: {raw}"
        )));
    }
    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(AppError::BadRequest(format!(
                "Invalid path segment inside world zip: {raw}"
            )));
        }
        parts.push(seg);
    }
    Ok(parts.join("/"))
}

pub fn extract_world_zip_safely(
    zip_path: &Path,
    server_dir: &Path,
    level_name: &str,
) -> AppResult<usize> {
    let file = BufReader::new(File::open(zip_path)?);
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| AppError::BadRequest(format!("Invalid .zip archive: {e}")))?;

    let mut level_dat_paths = Vec::new();
    let mut top_folders = std::collections::HashSet::new();

    for idx in 0..archive.len() {
        let entry = archive
            .by_index(idx)
            .map_err(|e| AppError::BadRequest(format!("Corrupt zip entry: {e}")))?;
        if entry.is_symlink() {
            return Err(AppError::BadRequest(
                "World archive contains unsupported symlink entry.".into(),
            ));
        }
        let rel = validate_zip_entry_rel(entry.name())?;
        if rel.is_empty() {
            continue;
        }
        if let Some(first) = rel.split('/').next() {
            top_folders.insert(first.to_string());
        }
        if rel == "level.dat" || rel.ends_with("/level.dat") {
            level_dat_paths.push(rel);
        }
    }

    let layout = if level_dat_paths.iter().any(|p| p == "level.dat") {
        ZipWorldLayout::RootToLevel
    } else {
        let one_deep: Vec<&String> = level_dat_paths
            .iter()
            .filter(|p| p.matches('/').count() == 1)
            .collect();
        if one_deep.is_empty() {
            return Err(AppError::BadRequest(
                "Archive does not contain a valid Minecraft world (missing level.dat).".into(),
            ));
        }
        let primary_folder = one_deep[0]
            .split('/')
            .next()
            .unwrap_or(level_name)
            .to_string();
        if top_folders.contains(&format!("{primary_folder}_nether"))
            || top_folders.contains(&format!("{primary_folder}_the_end"))
        {
            ZipWorldLayout::MultiDimToServerRoot
        } else {
            ZipWorldLayout::StripSingleFolder(primary_folder)
        }
    };

    remove_world_directories(server_dir, level_name)?;
    fs::create_dir_all(server_dir)?;

    let mut extracted = 0usize;
    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| AppError::BadRequest(format!("Corrupt zip entry: {e}")))?;
        let rel = validate_zip_entry_rel(entry.name())?;
        if rel.is_empty() {
            continue;
        }

        let dest_rel = match &layout {
            ZipWorldLayout::RootToLevel => format!("{level_name}/{rel}"),
            ZipWorldLayout::StripSingleFolder(prefix) => {
                let Some(stripped) = rel.strip_prefix(&format!("{prefix}/")) else {
                    if rel == *prefix {
                        continue;
                    }
                    continue;
                };
                if stripped.is_empty() {
                    continue;
                }
                format!("{level_name}/{stripped}")
            }
            ZipWorldLayout::MultiDimToServerRoot => {
                // Remap top-level world*/ to active level_name*
                if let Some((first, rest)) = rel.split_once('/') {
                    if first.ends_with("_nether") {
                        format!("{level_name}_nether/{rest}")
                    } else if first.ends_with("_the_end") {
                        format!("{level_name}_the_end/{rest}")
                    } else {
                        format!("{level_name}/{rest}")
                    }
                } else {
                    continue;
                }
            }
        };

        // Never restore stale session.lock from an uploaded zip
        if dest_rel.ends_with("/session.lock") {
            continue;
        }

        let target = safe_join_relative(server_dir, &dest_rel)?;
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = BufWriter::new(File::create(&target)?);
            std::io::copy(&mut entry, &mut out)?;
            extracted += 1;
        }
    }

    Ok(extracted)
}

#[derive(Deserialize, Default)]
struct UploadWorldQuery {
    backup_first: Option<bool>,
}

async fn upload_world_zip(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<UploadWorldQuery>,
    mut multipart: Multipart,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::ConfigEdit).await?;
    let server_dir = server_data_dir(&state.config, &server.id);

    let tmp_dir = state.config.data_dir.join("tmp");
    tokio::fs::create_dir_all(&tmp_dir).await?;
    let tmp_zip: PathBuf = tmp_dir.join(format!("world-upload-{}.zip", Uuid::new_v4()));

    let mut backup_first = query.backup_first.unwrap_or(true);
    let mut got_file = false;

    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Multipart error: {e}")))?
    {
        let field_name = field.name().unwrap_or_default().to_string();
        if field_name == "backup_first" {
            let text = field.text().await.unwrap_or_default();
            backup_first = text.trim() != "false";
            continue;
        }
        if field_name == "file" {
            let fname = field.file_name().unwrap_or_default().to_ascii_lowercase();
            if !fname.ends_with(".zip") {
                return Err(AppError::BadRequest(
                    "World upload must be a .zip archive.".into(),
                ));
            }
            let mut file = tokio::fs::File::create(&tmp_zip).await?;
            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|e| AppError::BadRequest(format!("Upload stream failed: {e}")))?
            {
                file.write_all(&chunk).await?;
            }
            file.flush().await?;
            got_file = true;
        }
    }

    if !got_file {
        let _ = tokio::fs::remove_file(&tmp_zip).await;
        return Err(AppError::BadRequest(
            "Missing 'file' field in upload.".into(),
        ));
    }

    if backup_first && server_dir.exists() {
        if let Err(err) = create_server_backup(
            &state,
            &server.id,
            &server.name,
            Some(format!(
                "Pre-Upload {}",
                Utc::now().format("%Y-%m-%d %H:%M")
            )),
            false,
            Some(&auth_user.id),
        )
        .await
        {
            let _ = tokio::fs::remove_file(&tmp_zip).await;
            return Err(err);
        }
    }

    stop_server_if_needed(
        &state,
        &server.id,
        server.container_id.as_deref(),
        server.sleep_proxy_container_id.as_deref(),
    )
    .await;

    let (_, props) = read_server_properties_map(&server_dir);
    let level_name = sanitize_level_name(props.get("level-name").map(String::as_str));

    let zip_clone = tmp_zip.clone();
    let dir_clone = server_dir.clone();
    let level_clone = level_name.clone();
    let extract_res = tokio::task::spawn_blocking(move || {
        extract_world_zip_safely(&zip_clone, &dir_clone, &level_clone)
    })
    .await
    .map_err(|e| AppError::Internal(format!("world extract panicked: {e}")))?;

    let _ = tokio::fs::remove_file(&tmp_zip).await;
    let files_extracted = extract_res?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.world_uploaded",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({
            "level_name": level_name,
            "files_extracted": files_extracted,
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    if auth_user.role != crate::auth::rbac::Role::Owner {
        notify_panel_event(
            &state,
            AlertLevel::Warning,
            format!("Custom World Uploaded: {}", server.name),
            format!(
                "User `{}` uploaded a custom world into `{}` ({} files).",
                auth_user.username, level_name, files_extracted
            ),
            vec![],
        );
    }

    Ok(Json(serde_json::json!({
        "ok": true,
        "level_name": level_name,
        "files_extracted": files_extracted,
        "message": format!("Uploaded world into '{level_name}' ({files_extracted} files). Start the server when ready.")
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn extracts_wrapped_world_zip_and_skips_session_lock() {
        let root = std::env::temp_dir().join(format!("od_world_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let zip_path = root.join("custom-world.zip");
        let server_dir = root.join("srv");

        fs::create_dir_all(server_dir.join("world")).unwrap();
        fs::write(server_dir.join("world/old_chunk.mca"), b"OLD").unwrap();

        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("MyCustomMap/level.dat", opts).unwrap();
            zw.write_all(b"NEW_LEVEL_DAT").unwrap();
            zw.start_file("MyCustomMap/session.lock", opts).unwrap();
            zw.write_all(b"STALE_LOCK").unwrap();
            zw.finish().unwrap();
        }

        let count = extract_world_zip_safely(&zip_path, &server_dir, "world").unwrap();
        assert_eq!(count, 1);
        assert_eq!(
            fs::read(server_dir.join("world/level.dat")).unwrap(),
            b"NEW_LEVEL_DAT"
        );
        assert!(!server_dir.join("world/old_chunk.mca").exists());
        assert!(!server_dir.join("world/session.lock").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_zip_without_level_dat_or_with_traversal() {
        let root = std::env::temp_dir().join(format!("od_world_bad_{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let zip_path = root.join("invalid.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("readme.txt", opts).unwrap();
            zw.write_all(b"not a world").unwrap();
            zw.finish().unwrap();
        }
        assert!(extract_world_zip_safely(&zip_path, &root.join("srv"), "world").is_err());
        assert!(validate_zip_entry_rel("../evil.txt").is_err());
        let _ = fs::remove_dir_all(&root);
    }
}

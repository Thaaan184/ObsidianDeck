use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use hmac::{Hmac, Mac};
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{info, warn};
use uuid::Uuid;

use crate::alerts::{notify_panel_event, AlertLevel};
use crate::config::AppConfig;
use crate::error::{AppError, AppResult};
use crate::minecraft::content::safe_join_relative;
use crate::settings::{load_panel_settings, PanelSettings};
use crate::state::AppState;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BackupRecord {
    pub id: String,
    pub server_id: String,
    pub name: String,
    pub file_name: String,
    pub storage_backend: String,
    pub s3_key: Option<String>,
    pub size_bytes: i64,
    pub sha256: String,
    pub status: String,
    pub created_by: Option<String>,
    pub created_at: String,
}

fn resolve_tz_or_default(raw: &str) -> Tz {
    raw.trim()
        .parse::<Tz>()
        .unwrap_or(chrono_tz::Asia::Jakarta)
}

fn default_interval_minutes() -> i64 {
    1440
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupScheduleRecord {
    pub server_id: String,
    pub enabled: bool,
    pub interval_minutes: i64,
    pub retention_count: i64,
    pub upload_to_s3: bool,
    pub schedule_mode: String,
    pub schedule_times: Vec<String>,
    pub timezone: String,
    pub last_run_at: Option<String>,
    pub next_run_at: Option<String>,
    pub last_error: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct BackupScheduleDbRow {
    server_id: String,
    enabled: bool,
    interval_minutes: i64,
    retention_count: i64,
    upload_to_s3: bool,
    schedule_mode: String,
    schedule_times: String,
    timezone: String,
    last_run_at: Option<String>,
    next_run_at: Option<String>,
    last_error: Option<String>,
    updated_at: String,
}

impl From<BackupScheduleDbRow> for BackupScheduleRecord {
    fn from(row: BackupScheduleDbRow) -> Self {
        let parsed_times = serde_json::from_str::<Vec<String>>(&row.schedule_times)
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["03:00".to_string()]);
        Self {
            server_id: row.server_id,
            enabled: row.enabled,
            interval_minutes: row.interval_minutes,
            retention_count: row.retention_count,
            upload_to_s3: row.upload_to_s3,
            schedule_mode: row.schedule_mode,
            schedule_times: parsed_times,
            timezone: row.timezone,
            last_run_at: row.last_run_at,
            next_run_at: row.next_run_at,
            last_error: row.last_error,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateBackupScheduleRequest {
    pub enabled: bool,
    #[serde(default = "default_interval_minutes")]
    pub interval_minutes: i64,
    pub retention_count: i64,
    #[serde(default)]
    pub upload_to_s3: bool,
    #[serde(default)]
    pub schedule_mode: Option<String>,
    #[serde(default)]
    pub schedule_times: Option<Vec<String>>,
}

pub fn parse_and_normalize_times(raw: &[String]) -> AppResult<Vec<String>> {
    if raw.is_empty() || raw.len() > 12 {
        return Err(AppError::BadRequest(
            "Provide between 1 and 12 daily backup time slots.".into(),
        ));
    }
    let mut parsed: Vec<(u32, u32)> = Vec::new();
    for entry in raw {
        let trimmed = entry.trim();
        let Some((h_str, m_str)) = trimmed.split_once(':') else {
            return Err(AppError::BadRequest(format!(
                "Invalid time slot '{trimmed}'. Expected HH:MM (24-hour format)."
            )));
        };
        if h_str.len() != 2 || m_str.len() != 2 {
            return Err(AppError::BadRequest(format!(
                "Invalid time slot '{trimmed}'. Expected HH:MM (24-hour format)."
            )));
        }
        let hour: u32 = h_str.parse().map_err(|_| {
            AppError::BadRequest(format!("Invalid hour in time slot '{trimmed}'."))
        })?;
        let minute: u32 = m_str.parse().map_err(|_| {
            AppError::BadRequest(format!("Invalid minute in time slot '{trimmed}'."))
        })?;
        if hour > 23 || minute > 59 {
            return Err(AppError::BadRequest(format!(
                "Time slot '{trimmed}' out of range (00:00 - 23:59)."
            )));
        }
        parsed.push((hour, minute));
    }
    parsed.sort_unstable();
    parsed.dedup();
    Ok(parsed
        .into_iter()
        .map(|(h, m)| format!("{h:02}:{m:02}"))
        .collect())
}

pub fn compute_next_run_tz(now_utc: DateTime<Utc>, times: &[String], tz: Tz) -> DateTime<Utc> {
    let now_local = now_utc.with_timezone(&tz);
    let today = now_local.date_naive();

    let mut parsed_times: Vec<NaiveTime> = times
        .iter()
        .filter_map(|s| NaiveTime::parse_from_str(s.trim(), "%H:%M").ok())
        .collect();
    if parsed_times.is_empty() {
        parsed_times.push(NaiveTime::from_hms_opt(3, 0, 0).unwrap());
    }
    parsed_times.sort_unstable();
    parsed_times.dedup();

    for t in &parsed_times {
        let naive_dt = today.and_time(*t);
        if let Some(candidate) = tz.from_local_datetime(&naive_dt).earliest()
            && candidate > now_local
        {
            return candidate.with_timezone(&Utc);
        }
    }

    let tomorrow = today.succ_opt().unwrap_or(today);
    let first = parsed_times[0];
    let tomorrow_dt = tomorrow.and_time(first);
    tz.from_local_datetime(&tomorrow_dt)
        .earliest()
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|| now_utc + ChronoDuration::hours(24))
}

pub async fn recalculate_daily_schedules_for_timezone(
    pool: &sqlx::SqlitePool,
    tz_name: &str,
) -> AppResult<()> {
    let tz = resolve_tz_or_default(tz_name);
    let rows = sqlx::query_as::<_, (String, bool, String)>(
        "SELECT server_id, enabled, schedule_times FROM backup_schedules WHERE schedule_mode = 'daily'",
    )
    .fetch_all(pool)
    .await?;

    let now = Utc::now();
    let now_iso = now.to_rfc3339();
    for (server_id, enabled, times_json) in rows {
        let times = serde_json::from_str::<Vec<String>>(&times_json)
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["03:00".to_string()]);
        let next_run = if enabled {
            Some(compute_next_run_tz(now, &times, tz).to_rfc3339())
        } else {
            None
        };
        sqlx::query(
            "UPDATE backup_schedules SET timezone = ?, next_run_at = ?, updated_at = ? WHERE server_id = ?",
        )
        .bind(tz.name())
        .bind(&next_run)
        .bind(&now_iso)
        .bind(&server_id)
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub fn server_data_dir(config: &AppConfig, server_id: &str) -> PathBuf {
    config.data_dir.join("servers").join(server_id)
}

pub fn backups_dir_for_server(config: &AppConfig, server_id: &str) -> PathBuf {
    config.data_dir.join("backups").join(server_id)
}

pub fn safe_backup_file_path(
    config: &AppConfig,
    server_id: &str,
    file_name: &str,
) -> AppResult<PathBuf> {
    if file_name.is_empty()
        || file_name.contains('/')
        || file_name.contains('\\')
        || file_name.contains("..")
        || !file_name.ends_with(".tar.zst")
    {
        return Err(AppError::BadRequest("Invalid backup archive filename.".into()));
    }
    Ok(backups_dir_for_server(config, server_id).join(file_name))
}

fn should_skip_backup_entry(name: &str, is_dir: bool) -> bool {
    if name == "session.lock" || name == ".DS_Store" || name == "Thumbs.db" {
        return true;
    }
    if !is_dir && (name.ends_with(".tmp") || name.contains(".tmp.") || name.ends_with(".lck")) {
        return true;
    }
    false
}

fn normalize_tar_rel_path(server_dir: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(server_dir).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(os) => parts.push(os.to_string_lossy().into_owned()),
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn append_directory_recursive<W: Write>(
    tar: &mut tar::Builder<W>,
    server_dir: &Path,
    current_dir: &Path,
) -> AppResult<()> {
    let entries = fs::read_dir(current_dir)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = meta.is_dir();
        if should_skip_backup_entry(&name, is_dir) {
            continue;
        }

        let Some(rel_name) = normalize_tar_rel_path(server_dir, &path) else {
            continue;
        };

        if is_dir {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Directory);
            header.set_mode(0o755);
            header.set_size(0);
            tar.append_data(&mut header, &rel_name, std::io::empty())
                .map_err(|e| AppError::Internal(format!("tar dir error: {e}")))?;
            append_directory_recursive(tar, server_dir, &path)?;
        } else if meta.is_file() {
            tar.append_path_with_name(&path, &rel_name)
                .map_err(|e| AppError::Internal(format!("tar file error ({rel_name}): {e}")))?;
        }
    }
    Ok(())
}

pub fn create_zstd_archive(server_dir: &Path, archive_path: &Path) -> AppResult<(u64, String)> {
    if !server_dir.exists() {
        return Err(AppError::NotFound(
            "Server directory does not exist on disk.".into(),
        ));
    }
    if let Some(parent) = archive_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let file = File::create(archive_path)?;
    let encoder = zstd::stream::Encoder::new(BufWriter::new(file), 3)
        .map_err(|e| AppError::Internal(format!("zstd init error: {e}")))?;
    let mut tar = tar::Builder::new(encoder);
    tar.follow_symlinks(false);

    append_directory_recursive(&mut tar, server_dir, server_dir)?;

    let encoder = tar
        .into_inner()
        .map_err(|e| AppError::Internal(format!("tar finalize error: {e}")))?;
    let mut writer = encoder
        .finish()
        .map_err(|e| AppError::Internal(format!("zstd finish error: {e}")))?;
    writer.flush()?;
    drop(writer);

    let meta = fs::metadata(archive_path)?;
    let mut f = BufReader::new(File::open(archive_path)?);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let sha256_hex = hex::encode(hasher.finalize());
    Ok((meta.len(), sha256_hex))
}

fn validate_tar_entry_path(raw_path: &str) -> AppResult<String> {
    let trimmed = raw_path.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "." {
        return Ok(String::new());
    }
    if trimmed.starts_with('/') || trimmed.contains('\\') || trimmed.contains('\0') {
        return Err(AppError::BadRequest(format!(
            "Unsafe path inside backup archive: {raw_path}"
        )));
    }
    let mut clean_parts = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(AppError::BadRequest(format!(
                "Invalid path segment inside backup archive: {raw_path}"
            )));
        }
        clean_parts.push(seg);
    }
    Ok(clean_parts.join("/"))
}

pub fn extract_zstd_archive(archive_path: &Path, server_dir: &Path) -> AppResult<()> {
    if !archive_path.exists() {
        return Err(AppError::NotFound("Backup archive file missing.".into()));
    }
    fs::create_dir_all(server_dir)?;

    // Pass 1: Pre-flight verify every entry for Tar-Slip or disallowed file types.
    {
        let file = BufReader::new(File::open(archive_path)?);
        let decoder = zstd::stream::Decoder::new(file)
            .map_err(|e| AppError::Internal(format!("zstd decode error: {e}")))?;
        let mut archive = tar::Archive::new(decoder);
        for entry in archive
            .entries()
            .map_err(|e| AppError::Internal(format!("tar read error: {e}")))?
        {
            let entry = entry.map_err(|e| AppError::Internal(format!("tar entry error: {e}")))?;
            let entry_type = entry.header().entry_type();
            if !(entry_type.is_file() || entry_type.is_dir()) {
                return Err(AppError::BadRequest(
                    "Backup archive contains unsupported link or special file entry.".into(),
                ));
            }
            let path = entry
                .path()
                .map_err(|e| AppError::BadRequest(format!("Invalid archive entry path: {e}")))?;
            let raw = path.to_string_lossy();
            let rel = validate_tar_entry_path(&raw)?;
            if !rel.is_empty() {
                let _ = safe_join_relative(server_dir, &rel)?;
            }
        }
    }

    // Clear active world directories before extracting so stale region chunks do not remain.
    for world_dir_name in ["world", "world_nether", "world_the_end"] {
        let target = server_dir.join(world_dir_name);
        if target.exists() {
            fs::remove_dir_all(&target)?;
        }
    }

    // Pass 2: Extract validated directories and regular files safely.
    let file = BufReader::new(File::open(archive_path)?);
    let decoder = zstd::stream::Decoder::new(file)
        .map_err(|e| AppError::Internal(format!("zstd decode error: {e}")))?;
    let mut archive = tar::Archive::new(decoder);
    for entry in archive
        .entries()
        .map_err(|e| AppError::Internal(format!("tar read error: {e}")))?
    {
        let mut entry = entry.map_err(|e| AppError::Internal(format!("tar entry error: {e}")))?;
        let entry_type = entry.header().entry_type();
        let raw = entry
            .path()
            .map_err(|e| AppError::BadRequest(format!("Invalid archive entry path: {e}")))?
            .to_string_lossy()
            .into_owned();
        let rel = validate_tar_entry_path(&raw)?;
        if rel.is_empty() {
            continue;
        }
        let target = safe_join_relative(server_dir, &rel)?;

        if entry_type.is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry_type.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = BufWriter::new(File::create(&target)?);
            std::io::copy(&mut entry, &mut out)?;
            out.flush()?;
        }
    }

    Ok(())
}

fn percent_encode_uri_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~' | '/') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

fn parse_s3_endpoint(endpoint: &str, bucket: &str, key: &str) -> AppResult<(String, String, String)> {
    let trimmed = endpoint.trim().trim_end_matches('/');
    let (scheme, rest) = if let Some(s) = trimmed.strip_prefix("https://") {
        ("https", s)
    } else if let Some(s) = trimmed.strip_prefix("http://") {
        ("http", s)
    } else {
        return Err(AppError::BadRequest(
            "S3 endpoint must start with https:// or http://".into(),
        ));
    };

    let (authority, prefix_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].trim_end_matches('/')),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return Err(AppError::BadRequest("S3 endpoint missing host.".into()));
    }

    let clean_bucket = bucket.trim().trim_matches('/');
    let clean_key = key.trim().trim_start_matches('/');
    let raw_path = if prefix_path.is_empty() {
        format!("/{clean_bucket}/{clean_key}")
    } else {
        format!("{prefix_path}/{clean_bucket}/{clean_key}")
    };
    let encoded_path = percent_encode_uri_path(&raw_path);
    let full_url = format!("{scheme}://{authority}{encoded_path}");
    Ok((full_url, authority.to_string(), encoded_path))
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(msg);
    mac.finalize().into_bytes().to_vec()
}

pub async fn s3_signed_request(
    client: &Client,
    settings: &PanelSettings,
    method: Method,
    object_key: &str,
    body: Option<Vec<u8>>,
) -> AppResult<reqwest::Response> {
    let secret_key = settings
        .s3_secret_key
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::BadRequest("S3 secret key is not configured.".into()))?;
    if settings.s3_access_key.trim().is_empty()
        || settings.s3_bucket.trim().is_empty()
        || settings.s3_endpoint.trim().is_empty()
    {
        return Err(AppError::BadRequest(
            "S3 endpoint, bucket, and access key are required.".into(),
        ));
    }

    let (url, host_header, canonical_uri) =
        parse_s3_endpoint(&settings.s3_endpoint, &settings.s3_bucket, object_key)?;
    let now = Utc::now();
    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = now.format("%Y%m%d").to_string();
    let region = if settings.s3_region.trim().is_empty() {
        "us-east-1"
    } else {
        settings.s3_region.trim()
    };

    let payload_bytes = body.unwrap_or_default();
    let payload_hash = hex::encode(Sha256::digest(&payload_bytes));

    let canonical_headers =
        format!("host:{host_header}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n");
    let signed_headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical_request = format!(
        "{}\n{}\n\n{}\n{}\n{}",
        method.as_str(),
        canonical_uri,
        canonical_headers,
        signed_headers,
        payload_hash
    );

    let credential_scope = format!("{date_stamp}/{region}/s3/aws4_request");
    let hashed_canonical = hex::encode(Sha256::digest(canonical_request.as_bytes()));
    let string_to_sign =
        format!("AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{hashed_canonical}");

    let k_date = hmac_sha256(
        format!("AWS4{secret_key}").as_bytes(),
        date_stamp.as_bytes(),
    );
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, b"s3");
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));

    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{credential_scope}, SignedHeaders={signed_headers}, Signature={signature}",
        settings.s3_access_key.trim()
    );

    let mut req = client
        .request(method.clone(), &url)
        .header("host", host_header)
        .header("x-amz-date", amz_date)
        .header("x-amz-content-sha256", payload_hash)
        .header("authorization", authorization);

    if matches!(method, Method::PUT) {
        req = req
            .header("content-type", "application/zstd")
            .body(payload_bytes);
    }

    let response = req
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("S3 request failed: {e}")))?;

    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(AppError::Internal(format!(
            "S3 returned HTTP {status}: {text}"
        )));
    }
    Ok(response)
}

pub async fn create_server_backup(
    state: &AppState,
    server_id: &str,
    server_name: &str,
    name: Option<String>,
    upload_to_s3: bool,
    created_by: Option<&str>,
) -> AppResult<BackupRecord> {
    let settings = load_panel_settings(&state.db, &state.config).await;
    if upload_to_s3 && !settings.s3_configured() {
        return Err(AppError::BadRequest(
            "S3 backup storage is not configured in Panel Settings.".into(),
        ));
    }

    let backup_id = Uuid::new_v4().to_string();
    let short_id = &backup_id[..8];
    let now = Utc::now();
    let tz = resolve_tz_or_default(&settings.timezone);
    let now_local = now.with_timezone(&tz);
    let file_name = format!("{}-{short_id}.tar.zst", now.format("%Y%m%d-%H%M%S"));
    let display_name = name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("Backup {} ({})", now_local.format("%Y-%m-%d %H:%M"), tz.name()));

    let server_dir = server_data_dir(&state.config, server_id);
    let archive_path = safe_backup_file_path(&state.config, server_id, &file_name)?;
    let archive_path_clone = archive_path.clone();

    let (size_bytes, sha256) = tokio::task::spawn_blocking(move || {
        create_zstd_archive(&server_dir, &archive_path_clone)
    })
    .await
    .map_err(|e| AppError::Internal(format!("backup task panicked: {e}")))??;

    let mut storage_backend = "local".to_string();
    let mut s3_key: Option<String> = None;

    if upload_to_s3 {
        let object_key = format!("obsidiandeck/{server_id}/{file_name}");
        let bytes = tokio::fs::read(&archive_path).await?;
        s3_signed_request(
            state.catalog.client(),
            &settings,
            Method::PUT,
            &object_key,
            Some(bytes),
        )
        .await?;
        storage_backend = "s3".to_string();
        s3_key = Some(object_key);
    }

    let record = BackupRecord {
        id: backup_id.clone(),
        server_id: server_id.to_string(),
        name: display_name.clone(),
        file_name: file_name.clone(),
        storage_backend: storage_backend.clone(),
        s3_key: s3_key.clone(),
        size_bytes: size_bytes as i64,
        sha256: sha256.clone(),
        status: "completed".to_string(),
        created_by: created_by.map(ToString::to_string),
        created_at: now.to_rfc3339(),
    };

    sqlx::query(
        "INSERT INTO backups (id, server_id, name, file_name, storage_backend, s3_key, size_bytes, sha256, status, created_by, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&record.id)
    .bind(&record.server_id)
    .bind(&record.name)
    .bind(&record.file_name)
    .bind(&record.storage_backend)
    .bind(&record.s3_key)
    .bind(record.size_bytes)
    .bind(&record.sha256)
    .bind(&record.status)
    .bind(&record.created_by)
    .bind(&record.created_at)
    .execute(&state.db)
    .await?;

    let schedule = get_or_default_schedule(state, server_id).await?;
    let _ = prune_old_backups(state, server_id, schedule.retention_count.max(1)).await;

    let size_mb = format!("{:.2} MB", (size_bytes as f64) / (1024.0 * 1024.0));
    notify_panel_event(
        state,
        AlertLevel::Success,
        format!("Backup Completed: {server_name}"),
        format!("Created archive `{display_name}` cleanly."),
        vec![
            ("Size", size_mb, true),
            ("Storage", storage_backend.to_uppercase(), true),
            ("SHA-256", short_id.to_string(), true),
        ],
    );

    Ok(record)
}

pub async fn ensure_local_backup_file(state: &AppState, backup: &BackupRecord) -> AppResult<PathBuf> {
    let local_path = safe_backup_file_path(&state.config, &backup.server_id, &backup.file_name)?;
    if local_path.exists() {
        return Ok(local_path);
    }

    if let Some(ref key) = backup.s3_key {
        let settings = load_panel_settings(&state.db, &state.config).await;
        if settings.s3_configured() {
            let resp = s3_signed_request(
                state.catalog.client(),
                &settings,
                Method::GET,
                key,
                None,
            )
            .await?;
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| AppError::Internal(format!("Failed reading S3 object: {e}")))?;
            if let Some(parent) = local_path.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::write(&local_path, &bytes).await?;
            return Ok(local_path);
        }
    }

    Err(AppError::NotFound(
        "Backup archive file is missing locally and S3 retrieval is unavailable.".into(),
    ))
}

pub async fn delete_backup_record(state: &AppState, backup: &BackupRecord) -> AppResult<()> {
    if let Some(ref key) = backup.s3_key {
        let settings = load_panel_settings(&state.db, &state.config).await;
        if settings.s3_configured()
            && let Err(err) = s3_signed_request(
                state.catalog.client(),
                &settings,
                Method::DELETE,
                key,
                None,
            )
            .await
        {
            warn!(error = %err, s3_key = %key, "failed deleting S3 backup object");
        }
    }

    if let Ok(local_path) =
        safe_backup_file_path(&state.config, &backup.server_id, &backup.file_name)
        && local_path.exists()
    {
        let _ = tokio::fs::remove_file(&local_path).await;
    }

    sqlx::query("DELETE FROM backups WHERE id = ?")
        .bind(&backup.id)
        .execute(&state.db)
        .await?;
    Ok(())
}

pub async fn prune_old_backups(
    state: &AppState,
    server_id: &str,
    retention_count: i64,
) -> AppResult<usize> {
    let keep = retention_count.max(1) as usize;
    let rows = sqlx::query_as::<_, BackupRecord>(
        "SELECT id, server_id, name, file_name, storage_backend, s3_key, size_bytes, sha256, status, created_by, created_at
         FROM backups WHERE server_id = ? ORDER BY created_at DESC",
    )
    .bind(server_id)
    .fetch_all(&state.db)
    .await?;

    if rows.len() <= keep {
        return Ok(0);
    }

    let mut removed = 0usize;
    for stale in rows.into_iter().skip(keep) {
        if delete_backup_record(state, &stale).await.is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

pub async fn get_or_default_schedule(
    state: &AppState,
    server_id: &str,
) -> AppResult<BackupScheduleRecord> {
    let existing = sqlx::query_as::<_, BackupScheduleDbRow>(
        "SELECT server_id, enabled, interval_minutes, retention_count, upload_to_s3, schedule_mode, schedule_times, timezone, last_run_at, next_run_at, last_error, updated_at
         FROM backup_schedules WHERE server_id = ?",
    )
    .bind(server_id)
    .fetch_optional(&state.db)
    .await?;

    let default_tz = load_panel_settings(&state.db, &state.config).await.timezone;

    Ok(existing
        .map(BackupScheduleRecord::from)
        .unwrap_or_else(|| BackupScheduleRecord {
            server_id: server_id.to_string(),
            enabled: false,
            interval_minutes: 1440,
            retention_count: 5,
            upload_to_s3: false,
            schedule_mode: "daily".to_string(),
            schedule_times: vec!["03:00".to_string()],
            timezone: default_tz,
            last_run_at: None,
            next_run_at: None,
            last_error: None,
            updated_at: Utc::now().to_rfc3339(),
        }))
}

pub async fn upsert_schedule(
    state: &AppState,
    server_id: &str,
    req: UpdateBackupScheduleRequest,
) -> AppResult<BackupScheduleRecord> {
    if !(15..=10080).contains(&req.interval_minutes) {
        return Err(AppError::BadRequest(
            "Backup interval must be between 15 and 10080 minutes (7 days).".into(),
        ));
    }
    if !(1..=100).contains(&req.retention_count) {
        return Err(AppError::BadRequest(
            "Retention count must be between 1 and 100 backups.".into(),
        ));
    }

    let settings = load_panel_settings(&state.db, &state.config).await;
    if req.upload_to_s3 && !settings.s3_configured() {
        return Err(AppError::BadRequest(
            "Configure S3 credentials in Panel Settings before enabling S3 scheduled uploads."
                .into(),
        ));
    }

    let schedule_mode = match req.schedule_mode.as_deref() {
        Some("daily") => "daily".to_string(),
        Some("interval") => "interval".to_string(),
        Some(other) => {
            return Err(AppError::BadRequest(format!(
                "Invalid schedule_mode '{other}'. Expected 'daily' or 'interval'."
            )));
        }
        None => {
            if req.schedule_times.is_some() {
                "daily".to_string()
            } else if req.interval_minutes != 1440 {
                "interval".to_string()
            } else {
                "daily".to_string()
            }
        }
    };

    let normalized_times = match req.schedule_times.as_deref() {
        Some(raw) => parse_and_normalize_times(raw)?,
        None => vec!["03:00".to_string()],
    };
    let schedule_times_json = serde_json::to_string(&normalized_times)
        .map_err(|e| AppError::Internal(format!("schedule times serialize failed: {e}")))?;

    let tz = resolve_tz_or_default(&settings.timezone);
    let now = Utc::now();
    let next_run_at = if req.enabled {
        if schedule_mode == "daily" {
            Some(compute_next_run_tz(now, &normalized_times, tz).to_rfc3339())
        } else {
            Some((now + ChronoDuration::minutes(req.interval_minutes)).to_rfc3339())
        }
    } else {
        None
    };

    sqlx::query(
        "INSERT INTO backup_schedules (server_id, enabled, interval_minutes, retention_count, upload_to_s3, schedule_mode, schedule_times, timezone, next_run_at, last_error, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?)
         ON CONFLICT(server_id) DO UPDATE SET
           enabled = excluded.enabled,
           interval_minutes = excluded.interval_minutes,
           retention_count = excluded.retention_count,
           upload_to_s3 = excluded.upload_to_s3,
           schedule_mode = excluded.schedule_mode,
           schedule_times = excluded.schedule_times,
           timezone = excluded.timezone,
           next_run_at = excluded.next_run_at,
           last_error = NULL,
           updated_at = excluded.updated_at",
    )
    .bind(server_id)
    .bind(if req.enabled { 1 } else { 0 })
    .bind(req.interval_minutes)
    .bind(req.retention_count)
    .bind(if req.upload_to_s3 { 1 } else { 0 })
    .bind(&schedule_mode)
    .bind(&schedule_times_json)
    .bind(tz.name())
    .bind(&next_run_at)
    .bind(now.to_rfc3339())
    .execute(&state.db)
    .await?;

    get_or_default_schedule(state, server_id).await
}

pub fn spawn_backup_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        // Skip first immediate tick so startup stays quiet for the first 30s.
        ticker.tick().await;
        loop {
            ticker.tick().await;
            if let Err(err) = run_due_scheduled_backups(&state).await {
                warn!(error = %err, "scheduled backup pass encountered an error");
            }
        }
    });
}

#[derive(sqlx::FromRow)]
struct DueScheduleTarget {
    server_id: String,
    server_name: String,
    container_id: Option<String>,
    status: String,
    interval_minutes: i64,
    upload_to_s3: bool,
    schedule_mode: String,
    schedule_times: String,
    timezone: String,
    next_run_at: Option<String>,
}

async fn run_due_scheduled_backups(state: &AppState) -> AppResult<()> {
    let now = Utc::now();
    let panel_tz = load_panel_settings(&state.db, &state.config).await.timezone;
    let targets = sqlx::query_as::<_, DueScheduleTarget>(
        "SELECT s.id AS server_id, s.name AS server_name, s.container_id, s.status,
                bs.interval_minutes, bs.upload_to_s3, bs.schedule_mode, bs.schedule_times, bs.timezone, bs.next_run_at
         FROM backup_schedules bs
         JOIN servers s ON s.id = bs.server_id
         WHERE bs.enabled = 1",
    )
    .fetch_all(&state.db)
    .await?;

    for target in targets {
        let is_due = match target.next_run_at.as_deref() {
            None => true,
            Some(ts) => DateTime::parse_from_rfc3339(ts)
                .map(|dt| dt.with_timezone(&Utc) <= now)
                .unwrap_or(true),
        };
        if !is_due {
            continue;
        }

        let tz = target
            .timezone
            .trim()
            .parse::<Tz>()
            .unwrap_or_else(|_| resolve_tz_or_default(&panel_tz));

        let next_run = if target.schedule_mode == "daily" {
            let times = serde_json::from_str::<Vec<String>>(&target.schedule_times)
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| vec!["03:00".to_string()]);
            compute_next_run_tz(now, &times, tz).to_rfc3339()
        } else {
            (now + ChronoDuration::minutes(target.interval_minutes)).to_rfc3339()
        };
        let _ = sqlx::query(
            "UPDATE backup_schedules SET last_run_at = ?, next_run_at = ?, updated_at = ? WHERE server_id = ?",
        )
        .bind(now.to_rfc3339())
        .bind(&next_run)
        .bind(now.to_rfc3339())
        .bind(&target.server_id)
        .execute(&state.db)
        .await;

        let is_running = matches!(target.status.as_str(), "online" | "running" | "starting");
        if is_running && let Some(ref cid) = target.container_id {
            let _ = state.runtime.send_command(cid, "save-off").await;
            let _ = state.runtime.send_command(cid, "save-all").await;
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }

        let now_local = now.with_timezone(&tz);
        let label = format!("Scheduled {} ({})", now_local.format("%Y-%m-%d %H:%M"), tz.name());
        let result = create_server_backup(
            state,
            &target.server_id,
            &target.server_name,
            Some(label),
            target.upload_to_s3,
            None,
        )
        .await;

        if is_running && let Some(ref cid) = target.container_id {
            let _ = state.runtime.send_command(cid, "save-on").await;
        }

        match result {
            Ok(rec) => {
                info!(server_id = %target.server_id, backup_id = %rec.id, "scheduled backup completed");
                let _ = sqlx::query(
                    "UPDATE backup_schedules SET last_error = NULL, updated_at = ? WHERE server_id = ?",
                )
                .bind(Utc::now().to_rfc3339())
                .bind(&target.server_id)
                .execute(&state.db)
                .await;
            }
            Err(err) => {
                let msg = err.to_string();
                warn!(server_id = %target.server_id, error = %msg, "scheduled backup failed");
                let _ = sqlx::query(
                    "UPDATE backup_schedules SET last_error = ?, updated_at = ? WHERE server_id = ?",
                )
                .bind(&msg)
                .bind(Utc::now().to_rfc3339())
                .bind(&target.server_id)
                .execute(&state.db)
                .await;

                notify_panel_event(
                    state,
                    AlertLevel::Critical,
                    format!("Scheduled Backup Failed: {}", target.server_name),
                    "Automatic backup job failed. Check S3 credentials or disk capacity.",
                    vec![("Error", msg, false)],
                );
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::put;
    use axum::Router;
    use std::sync::{Arc, Mutex};

    #[test]
    fn backup_create_and_restore_roundtrip_skips_session_lock() {
        let root = std::env::temp_dir().join(format!("od_backup_test_{}", Uuid::new_v4()));
        let server_dir = root.join("server");
        let archive_path = root.join("backup.tar.zst");

        fs::create_dir_all(server_dir.join("world")).unwrap();
        fs::write(server_dir.join("world/level.dat"), b"LEVEL_DATA_V1").unwrap();
        fs::write(server_dir.join("world/session.lock"), b"LOCKED").unwrap();
        fs::write(server_dir.join("server.properties"), b"motd=ObsidianDeck\n").unwrap();
        fs::write(server_dir.join("scratch.tmp"), b"TEMP").unwrap();

        let (size, sha) = create_zstd_archive(&server_dir, &archive_path).unwrap();
        assert!(size > 0);
        assert_eq!(sha.len(), 64);

        // Mutate state + add stale file in world/ to test clean world replacement, and restore to a clean dir too
        fs::write(server_dir.join("world/level.dat"), b"CORRUPTED").unwrap();
        fs::write(server_dir.join("world/stale.mca"), b"STALE").unwrap();

        let clean_restore = root.join("clean_restore");
        extract_zstd_archive(&archive_path, &clean_restore).unwrap();
        assert!(!clean_restore.join("world/session.lock").exists());
        assert!(!clean_restore.join("scratch.tmp").exists());
        assert_eq!(
            fs::read(clean_restore.join("world/level.dat")).unwrap(),
            b"LEVEL_DATA_V1"
        );

        extract_zstd_archive(&archive_path, &server_dir).unwrap();

        assert_eq!(
            fs::read(server_dir.join("world/level.dat")).unwrap(),
            b"LEVEL_DATA_V1"
        );
        assert_eq!(
            fs::read(server_dir.join("server.properties")).unwrap(),
            b"motd=ObsidianDeck\n"
        );
        assert!(!server_dir.join("world/stale.mca").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn validate_tar_entry_path_blocks_tar_slip() {
        assert!(validate_tar_entry_path("../outside.txt").is_err());
        assert!(validate_tar_entry_path("/etc/passwd").is_err());
        assert!(validate_tar_entry_path("world\\..\\evil").is_err());
        assert_eq!(
            validate_tar_entry_path("world/region/r.0.0.mca").unwrap(),
            "world/region/r.0.0.mca"
        );
    }

    #[derive(Clone, Default)]
    struct MockS3State {
        stored: Arc<Mutex<Option<Vec<u8>>>>,
        last_auth: Arc<Mutex<String>>,
    }

    async fn mock_put(
        State(st): State<MockS3State>,
        headers: HeaderMap,
        body: axum::body::Bytes,
    ) -> StatusCode {
        let auth = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        *st.last_auth.lock().unwrap() = auth;
        *st.stored.lock().unwrap() = Some(body.to_vec());
        StatusCode::OK
    }

    async fn mock_get(State(st): State<MockS3State>) -> (StatusCode, Vec<u8>) {
        match st.stored.lock().unwrap().clone() {
            Some(bytes) => (StatusCode::OK, bytes),
            None => (StatusCode::NOT_FOUND, Vec::new()),
        }
    }

    async fn mock_delete(State(st): State<MockS3State>) -> StatusCode {
        *st.stored.lock().unwrap() = None;
        StatusCode::NO_CONTENT
    }

    #[tokio::test]
    async fn s3_sigv4_put_get_delete_against_local_server() {
        let s3_state = MockS3State::default();
        let app = Router::new()
            .route(
                "/mc-backups/obsidiandeck/srv1/test.tar.zst",
                put(mock_put).get(mock_get).delete(mock_delete),
            )
            .with_state(s3_state.clone());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let settings = PanelSettings {
            public_panel_url: String::new(),
            public_java_address: String::new(),
            public_bedrock_address: String::new(),
            session_idle_timeout_minutes: 30,
            timezone: "Asia/Jakarta".to_string(),
            curseforge_api_key: None,
            discord_webhook_url: None,
            s3_endpoint: format!("http://{addr}"),
            s3_bucket: "mc-backups".to_string(),
            s3_region: "auto".to_string(),
            s3_access_key: "ACCESS123".to_string(),
            s3_secret_key: Some("SECRET456".to_string()),
        };

        let client = Client::new();
        let payload = b"zstd-payload-bytes".to_vec();
        s3_signed_request(
            &client,
            &settings,
            Method::PUT,
            "obsidiandeck/srv1/test.tar.zst",
            Some(payload.clone()),
        )
        .await
        .unwrap();

        let auth = s3_state.last_auth.lock().unwrap().clone();
        assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=ACCESS123/"));
        assert!(auth.contains("/auto/s3/aws4_request"));

        let got = s3_signed_request(
            &client,
            &settings,
            Method::GET,
            "obsidiandeck/srv1/test.tar.zst",
            None,
        )
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
        assert_eq!(got.as_ref(), payload.as_slice());

        s3_signed_request(
            &client,
            &settings,
            Method::DELETE,
            "obsidiandeck/srv1/test.tar.zst",
            None,
        )
        .await
        .unwrap();
        assert!(s3_state.stored.lock().unwrap().is_none());
    }

    #[test]
    fn computes_daily_tz_schedule_next_run_and_validates_times() {
        let normalized = parse_and_normalize_times(&[
            "15:00".to_string(),
            "03:00".to_string(),
            "15:00".to_string(),
        ])
        .unwrap();
        assert_eq!(normalized, vec!["03:00".to_string(), "15:00".to_string()]);

        assert!(parse_and_normalize_times(&[]).is_err());
        assert!(parse_and_normalize_times(&["25:00".to_string()]).is_err());

        // 2026-12-07 07:00 UTC == 14:00 Asia/Jakarta -> picks 15:00 same day (08:00 UTC)
        let now1 = DateTime::parse_from_rfc3339("2026-12-07T07:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let next1 = compute_next_run_tz(now1, &normalized, chrono_tz::Asia::Jakarta);
        assert_eq!(next1.to_rfc3339(), "2026-12-07T08:00:00+00:00");

        // 2026-12-07 10:00 UTC == 17:00 Asia/Jakarta -> wraps to 03:00 next day (2026-12-07 20:00 UTC)
        let now2 = DateTime::parse_from_rfc3339("2026-12-07T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let next2 = compute_next_run_tz(now2, &normalized, chrono_tz::Asia::Jakarta);
        assert_eq!(next2.to_rfc3339(), "2026-12-07T20:00:00+00:00");

        // In UTC, 10:00 UTC -> picks 15:00 UTC same day
        let next_utc = compute_next_run_tz(now2, &normalized, chrono_tz::UTC);
        assert_eq!(next_utc.to_rfc3339(), "2026-12-07T15:00:00+00:00");
    }
}

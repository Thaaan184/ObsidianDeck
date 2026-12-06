use chrono::{DateTime, Duration, Utc};
use cookie::time::Duration as CookieDuration;
use cookie::{Cookie, SameSite};
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use uuid::Uuid;

use crate::error::AppResult;

pub const SESSION_COOKIE_NAME: &str = "obsidiandeck_session";
pub const SESSION_TTL_DAYS: i64 = 7;

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct SessionInfo {
    pub id: String,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub expires_at: String,
    pub created_at: String,
    pub last_seen_at: String,
}

pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn hash_token(raw_token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn build_session_cookie(raw_token: String, secure: bool) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE_NAME, raw_token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(CookieDuration::days(SESSION_TTL_DAYS))
        .build()
}

pub fn build_clear_cookie(secure: bool) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE_NAME, ""))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(CookieDuration::seconds(0))
        .build()
}

pub async fn create_session(
    pool: &SqlitePool,
    user_id: &str,
    ip_address: Option<String>,
    user_agent: Option<String>,
) -> AppResult<(String, String)> {
    let session_id = Uuid::new_v4().to_string();
    let raw_token = generate_token();
    let token_hash = hash_token(&raw_token);
    let now = Utc::now();
    let expires = now + Duration::days(SESSION_TTL_DAYS);

    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, ip_address, user_agent, expires_at, created_at, last_seen_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&session_id)
    .bind(user_id)
    .bind(&token_hash)
    .bind(ip_address)
    .bind(user_agent)
    .bind(expires.to_rfc3339())
    .bind(now.to_rfc3339())
    .bind(now.to_rfc3339())
    .execute(pool)
    .await?;

    Ok((session_id, raw_token))
}

pub async fn lookup_session_user_id(
    pool: &SqlitePool,
    raw_token: &str,
    idle_timeout_minutes: i64,
    touch_last_seen: bool,
) -> AppResult<Option<(String, String)>> {
    let token_hash = hash_token(raw_token);
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT id, user_id, expires_at, last_seen_at FROM sessions WHERE token_hash = ?",
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await?;

    let Some((session_id, user_id, expires_at, last_seen_at)) = row else {
        return Ok(None);
    };

    let now = Utc::now();
    let parsed_exp = DateTime::parse_from_rfc3339(&expires_at)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| now - Duration::seconds(1));

    let parsed_last_seen = DateTime::parse_from_rfc3339(&last_seen_at)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| now - Duration::seconds(1));

    let idle_deadline = parsed_last_seen + Duration::minutes(idle_timeout_minutes.clamp(5, 1440));

    if parsed_exp <= now || idle_deadline <= now {
        sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(&session_id)
            .execute(pool)
            .await?;
        return Ok(None);
    }

    if touch_last_seen {
        sqlx::query("UPDATE sessions SET last_seen_at = ? WHERE id = ?")
            .bind(now.to_rfc3339())
            .bind(&session_id)
            .execute(pool)
            .await?;
    }

    Ok(Some((session_id, user_id)))
}

pub async fn revoke_session_by_id(
    pool: &SqlitePool,
    session_id: &str,
    user_id: &str,
) -> AppResult<bool> {
    let res = sqlx::query("DELETE FROM sessions WHERE id = ? AND user_id = ?")
        .bind(session_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

pub async fn revoke_other_sessions(
    pool: &SqlitePool,
    user_id: &str,
    keep_session_id: &str,
) -> AppResult<()> {
    sqlx::query("DELETE FROM sessions WHERE user_id = ? AND id != ?")
        .bind(user_id)
        .bind(keep_session_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_user_sessions(pool: &SqlitePool, user_id: &str) -> AppResult<Vec<SessionInfo>> {
    let rows = sqlx::query_as::<_, SessionInfo>(
        "SELECT id, ip_address, user_agent, expires_at, created_at, last_seen_at
         FROM sessions WHERE user_id = ? ORDER BY last_seen_at DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

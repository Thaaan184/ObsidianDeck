use chrono::Utc;
use sqlx::SqlitePool;
use uuid::Uuid;

use crate::audit::record_audit;
use crate::auth::password::{hash_password, validate_password_policy};
use crate::error::{AppError, AppResult};

pub fn clean_username(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 3 || trimmed.len() > 32 {
        return Err(AppError::BadRequest(
            "Username must be between 3 and 32 characters.".to_string(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(AppError::BadRequest(
            "Username may only contain letters, numbers, underscores, and hyphens.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn clean_email(raw: Option<String>) -> AppResult<Option<String>> {
    match raw {
        None => Ok(None),
        Some(v) => {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            if !trimmed.contains('@') || trimmed.len() > 120 {
                return Err(AppError::BadRequest("Invalid email format.".to_string()));
            }
            Ok(Some(trimmed.to_string()))
        }
    }
}

/// Provisions the single root Owner account inside a transaction when no users exist yet.
pub async fn create_owner_account(
    pool: &SqlitePool,
    username: &str,
    email: Option<String>,
    password: &str,
) -> AppResult<String> {
    let username = clean_username(username)?;
    let email = clean_email(email)?;
    validate_password_policy(password)?;
    let password_hash = hash_password(password)?;

    let mut tx = pool.begin().await?;
    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&mut *tx)
        .await?;
    if count.0 > 0 {
        return Err(AppError::Conflict(
            "Panel is already initialized with an Owner account.".to_string(),
        ));
    }

    let user_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, role, global_permissions, is_active, created_at, updated_at)
         VALUES (?, ?, ?, ?, 'owner', '[]', 1, ?, ?)",
    )
    .bind(&user_id)
    .bind(&username)
    .bind(&email)
    .bind(&password_hash)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    record_audit(
        pool,
        Some(&user_id),
        &username,
        "auth.owner_initialized",
        Some("user"),
        Some(&user_id),
        None,
        Some("host-cli"),
    )
    .await;

    Ok(user_id)
}

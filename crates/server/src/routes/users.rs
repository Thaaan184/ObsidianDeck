use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, patch, put};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::audit::record_audit;
use crate::auth::middleware::{extract_client_ip, AuthUser};
use crate::auth::password::{hash_password, validate_password_policy};
use crate::auth::rbac::{
    can_manage_target_user, has_global_permission, GlobalPermission, Role, ServerPermission,
};
use crate::error::{AppError, AppResult};
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_users).post(create_user))
        .route("/{id}", patch(update_user).delete(delete_user))
        .route("/{id}/servers/{server_id}", put(assign_server_permissions))
}

#[derive(Serialize)]
pub struct UserListItem {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub role: Role,
    pub global_permissions: Vec<GlobalPermission>,
    pub totp_enabled: bool,
    pub is_active: bool,
    pub created_at: String,
}

#[derive(sqlx::FromRow)]
struct UserRow {
    id: String,
    username: String,
    email: Option<String>,
    role: String,
    global_permissions: String,
    totp_enabled: i64,
    is_active: i64,
    created_at: String,
}

impl UserRow {
    fn into_item(self) -> UserListItem {
        UserListItem {
            id: self.id,
            username: self.username,
            email: self.email,
            role: Role::parse(&self.role).unwrap_or(Role::SubUser),
            global_permissions: serde_json::from_str(&self.global_permissions).unwrap_or_default(),
            totp_enabled: self.totp_enabled != 0,
            is_active: self.is_active != 0,
            created_at: self.created_at,
        }
    }
}

#[derive(Deserialize)]
pub struct CreateUserRequest {
    pub username: String,
    pub email: Option<String>,
    pub password: String,
    pub role: Role,
    #[serde(default)]
    pub global_permissions: Vec<GlobalPermission>,
}

#[derive(Deserialize)]
pub struct UpdateUserRequest {
    pub email: Option<String>,
    pub password: Option<String>,
    pub role: Option<Role>,
    pub global_permissions: Option<Vec<GlobalPermission>>,
    pub is_active: Option<bool>,
}

async fn list_users(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    if !has_global_permission(&auth_user.as_actor(), GlobalPermission::UsersManage) {
        return Err(AppError::Forbidden(
            "Missing users.manage permission.".to_string(),
        ));
    }

    let rows = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, email, role, global_permissions, totp_enabled, is_active, created_at
         FROM users ORDER BY CASE role WHEN 'owner' THEN 0 WHEN 'sub_admin' THEN 1 ELSE 2 END, username ASC",
    )
    .fetch_all(&state.db)
    .await?;

    let users: Vec<UserListItem> = rows.into_iter().map(UserRow::into_item).collect();
    Ok(Json(serde_json::json!({ "users": users })))
}

async fn create_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Json(payload): Json<CreateUserRequest>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    can_manage_target_user(
        &auth_user.as_actor(),
        None,
        payload.role,
        &payload.global_permissions,
    )
    .map_err(|msg| AppError::Forbidden(msg.to_string()))?;

    let username = payload.username.trim().to_string();
    if username.len() < 3
        || username.len() > 32
        || !username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(AppError::BadRequest(
            "Username must be 3-32 alphanumeric, underscore, or hyphen characters.".to_string(),
        ));
    }

    let email = payload
        .email
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(ref addr) = email
        && (!addr.contains('@') || addr.len() > 120)
    {
        return Err(AppError::BadRequest("Invalid email format.".to_string()));
    }

    validate_password_policy(&payload.password)?;
    let password_hash = hash_password(&payload.password)?;

    let user_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let perms_json = serde_json::to_string(&payload.global_permissions).unwrap_or_else(|_| "[]".into());

    let insert_res = sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, role, global_permissions, is_active, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?)",
    )
    .bind(&user_id)
    .bind(&username)
    .bind(&email)
    .bind(&password_hash)
    .bind(payload.role.as_str())
    .bind(&perms_json)
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await;

    if let Err(err) = insert_res {
        if let sqlx::Error::Database(ref db_err) = err
            && db_err.is_unique_violation()
        {
            return Err(AppError::Conflict(
                "Username or email is already in use.".to_string(),
            ));
        }
        return Err(AppError::Database(err));
    }

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "users.created",
        Some("user"),
        Some(&user_id),
        Some(serde_json::json!({ "username": username, "role": payload.role })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "user": UserListItem {
                id: user_id,
                username,
                email,
                role: payload.role,
                global_permissions: payload.global_permissions,
                totp_enabled: false,
                is_active: true,
                created_at: now,
            }
        })),
    ))
}

async fn update_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(target_id): Path<String>,
    Json(payload): Json<UpdateUserRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let existing = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, email, role, global_permissions, totp_enabled, is_active, created_at
         FROM users WHERE id = ?",
    )
    .bind(&target_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("User not found.".to_string()))?;

    let existing_role = Role::parse(&existing.role).unwrap_or(Role::SubUser);
    let existing_perms: Vec<GlobalPermission> =
        serde_json::from_str(&existing.global_permissions).unwrap_or_default();

    let requested_role = payload.role.unwrap_or(existing_role);
    let requested_perms = match payload.global_permissions {
        Some(p) => p,
        None if requested_role == Role::SubUser => Vec::new(),
        None => existing_perms,
    };

    can_manage_target_user(
        &auth_user.as_actor(),
        Some((&existing.id, existing_role)),
        requested_role,
        &requested_perms,
    )
    .map_err(|msg| AppError::Forbidden(msg.to_string()))?;

    let new_email = match payload.email {
        Some(v) => {
            let trimmed = v.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                if !trimmed.contains('@') || trimmed.len() > 120 {
                    return Err(AppError::BadRequest("Invalid email format.".to_string()));
                }
                Some(trimmed)
            }
        }
        None => existing.email,
    };

    let new_active = payload.is_active.unwrap_or(existing.is_active != 0);
    let perms_json = serde_json::to_string(&requested_perms).unwrap_or_else(|_| "[]".into());
    let now = Utc::now().to_rfc3339();

    if let Some(new_pw) = payload.password.as_deref().filter(|s| !s.is_empty()) {
        validate_password_policy(new_pw)?;
        let hash = hash_password(new_pw)?;
        sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
            .bind(hash)
            .bind(&target_id)
            .execute(&state.db)
            .await?;
    }

    let update_res = sqlx::query(
        "UPDATE users SET email = ?, role = ?, global_permissions = ?, is_active = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&new_email)
    .bind(requested_role.as_str())
    .bind(&perms_json)
    .bind(if new_active { 1 } else { 0 })
    .bind(&now)
    .bind(&target_id)
    .execute(&state.db)
    .await;

    if let Err(err) = update_res {
        if let sqlx::Error::Database(ref db_err) = err
            && db_err.is_unique_violation()
        {
            return Err(AppError::Conflict("Email is already in use.".to_string()));
        }
        return Err(AppError::Database(err));
    }

    if !new_active {
        sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(&target_id)
            .execute(&state.db)
            .await?;
    }

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "users.updated",
        Some("user"),
        Some(&target_id),
        Some(serde_json::json!({ "role": requested_role, "is_active": new_active })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({
        "user": UserListItem {
            id: existing.id,
            username: existing.username,
            email: new_email,
            role: requested_role,
            global_permissions: requested_perms,
            totp_enabled: existing.totp_enabled != 0,
            is_active: new_active,
            created_at: existing.created_at,
        }
    })))
}

async fn delete_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(target_id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let existing = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, email, role, global_permissions, totp_enabled, is_active, created_at
         FROM users WHERE id = ?",
    )
    .bind(&target_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("User not found.".to_string()))?;

    let existing_role = Role::parse(&existing.role).unwrap_or(Role::SubUser);
    can_manage_target_user(
        &auth_user.as_actor(),
        Some((&existing.id, existing_role)),
        existing_role,
        &[],
    )
    .map_err(|msg| AppError::Forbidden(msg.to_string()))?;

    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(&target_id)
        .execute(&state.db)
        .await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "users.deleted",
        Some("user"),
        Some(&target_id),
        Some(serde_json::json!({ "username": existing.username })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct AssignServerPermissionsRequest {
    pub permissions: Vec<ServerPermission>,
}

async fn assign_server_permissions(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path((target_id, server_id)): Path<(String, String)>,
    Json(payload): Json<AssignServerPermissionsRequest>,
) -> AppResult<Json<serde_json::Value>> {
    if !has_global_permission(&auth_user.as_actor(), GlobalPermission::UsersManage) {
        return Err(AppError::Forbidden(
            "Missing users.manage permission.".to_string(),
        ));
    }

    let target_exists: Option<(String,)> = sqlx::query_as("SELECT role FROM users WHERE id = ?")
        .bind(&target_id)
        .fetch_optional(&state.db)
        .await?;
    let Some((target_role,)) = target_exists else {
        return Err(AppError::NotFound("User not found.".to_string()));
    };
    if target_role == "owner" {
        return Err(AppError::BadRequest(
            "Owner implicitly holds all server permissions.".to_string(),
        ));
    }

    let server_exists: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM servers WHERE id = ?")
        .bind(&server_id)
        .fetch_one(&state.db)
        .await?;
    if server_exists.0 == 0 {
        return Err(AppError::NotFound("Server not found.".to_string()));
    }

    if payload.permissions.is_empty() {
        sqlx::query("DELETE FROM server_permissions WHERE user_id = ? AND server_id = ?")
            .bind(&target_id)
            .bind(&server_id)
            .execute(&state.db)
            .await?;
    } else {
        let perms_json =
            serde_json::to_string(&payload.permissions).unwrap_or_else(|_| "[]".into());
        sqlx::query(
            "INSERT INTO server_permissions (user_id, server_id, permissions) VALUES (?, ?, ?)
             ON CONFLICT(user_id, server_id) DO UPDATE SET permissions = excluded.permissions",
        )
        .bind(&target_id)
        .bind(&server_id)
        .bind(&perms_json)
        .execute(&state.db)
        .await?;
    }

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "users.server_permissions_updated",
        Some("server"),
        Some(&server_id),
        Some(serde_json::json!({ "target_user_id": target_id, "permissions": payload.permissions })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({
        "user_id": target_id,
        "server_id": server_id,
        "permissions": payload.permissions
    })))
}

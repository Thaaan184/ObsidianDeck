use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use uuid::Uuid;

use crate::audit::record_audit;
use crate::auth::middleware::{extract_client_ip, request_is_https, AuthUser};
use crate::auth::password::{hash_password, validate_password_policy, verify_password};
use crate::auth::rbac::Role;
use crate::auth::session::{
    build_clear_cookie, build_session_cookie, create_session, list_user_sessions,
    revoke_other_sessions, revoke_session_by_id,
};
use crate::auth::totp::{
    consume_recovery_code, generate_enrollment, generate_recovery_codes, verify_totp_code,
};
use crate::error::{AppError, AppResult};
use crate::state::PendingTwoFaChallenge;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/setup", post(setup_owner))
        .route("/login", post(login))
        .route("/2fa/verify", post(verify_two_fa_login))
        .route("/logout", post(logout))
        .route("/me", get(me))
        .route("/password", post(change_password))
        .route("/sessions", get(list_sessions))
        .route("/sessions/{id}", delete(delete_session))
        .route("/2fa/enroll", post(enroll_two_fa))
        .route("/2fa/confirm", post(confirm_two_fa))
        .route("/2fa/disable", post(disable_two_fa))
}

#[derive(Deserialize)]
pub struct SetupRequest {
    pub username: String,
    pub email: Option<String>,
    pub password: String,
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct TwoFaVerifyRequest {
    pub challenge_token: String,
    pub code: String,
}

#[derive(Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Deserialize)]
pub struct ConfirmTwoFaRequest {
    pub code: String,
}

#[derive(Deserialize)]
pub struct DisableTwoFaRequest {
    pub password: String,
}

#[derive(Serialize)]
pub struct UserProfileResponse {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub role: Role,
    pub global_permissions: Vec<String>,
    pub totp_enabled: bool,
}

#[derive(sqlx::FromRow)]
struct LoginUserRow {
    id: String,
    username: String,
    email: Option<String>,
    password_hash: String,
    role: String,
    global_permissions: String,
    totp_secret: Option<String>,
    totp_enabled: i64,
    recovery_codes_json: Option<String>,
    is_active: i64,
}

fn clean_username(raw: &str) -> AppResult<String> {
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

fn clean_email(raw: Option<String>) -> AppResult<Option<String>> {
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

async fn setup_owner(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<SetupRequest>,
) -> AppResult<Response> {
    let username = clean_username(&payload.username)?;
    let email = clean_email(payload.email)?;
    validate_password_policy(&payload.password)?;
    let password_hash = hash_password(&payload.password)?;

    let mut tx = state.db.begin().await?;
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

    let ip = extract_client_ip(&headers);
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let (_, raw_token) = create_session(&state.db, &user_id, ip.clone(), ua).await?;
    record_audit(
        &state.db,
        Some(&user_id),
        &username,
        "auth.owner_initialized",
        Some("user"),
        Some(&user_id),
        None,
        ip.as_deref(),
    )
    .await;

    let secure = request_is_https(&headers, state.config.cookie_secure);
    let cookie = build_session_cookie(raw_token, secure);
    let body = Json(serde_json::json!({
        "user": {
            "id": user_id,
            "username": username,
            "email": email,
            "role": "owner",
            "global_permissions": [],
            "totp_enabled": false
        }
    }));

    Ok((
        StatusCode::CREATED,
        [(header::SET_COOKIE, cookie.to_string())],
        body,
    )
        .into_response())
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> AppResult<Response> {
    let ip = extract_client_ip(&headers);
    let key = format!(
        "{}:{}",
        ip.as_deref().unwrap_or("direct"),
        payload.username.trim().to_ascii_lowercase()
    );
    if let Err(retry_after_secs) = state.rate_limiter.check_and_record(&key) {
        return Err(AppError::RateLimited {
            message: "Too many login attempts. Please wait before trying again.".to_string(),
            retry_after_secs,
        });
    }

    let user = sqlx::query_as::<_, LoginUserRow>(
        "SELECT id, username, email, password_hash, role, global_permissions, totp_secret, totp_enabled, recovery_codes_json, is_active
         FROM users WHERE username = ?",
    )
    .bind(payload.username.trim())
    .fetch_optional(&state.db)
    .await?;

    let Some(user) = user else {
        return Err(AppError::Unauthorized(
            "Invalid username or password.".to_string(),
        ));
    };

    if user.is_active == 0 {
        return Err(AppError::Forbidden("Account is disabled.".to_string()));
    }

    if !verify_password(&payload.password, &user.password_hash) {
        return Err(AppError::Unauthorized(
            "Invalid username or password.".to_string(),
        ));
    }

    state.rate_limiter.clear_key(&key);

    if user.totp_enabled != 0 {
        let challenge_token = crate::auth::session::generate_token();
        let mut guard = state
            .two_fa_challenges
            .lock()
            .map_err(|_| AppError::Internal("challenge lock poisoned".to_string()))?;
        let now = Instant::now();
        guard.retain(|_, v| v.expires_at > now);
        guard.insert(
            challenge_token.clone(),
            PendingTwoFaChallenge {
                user_id: user.id.clone(),
                expires_at: now + Duration::from_secs(300),
            },
        );
        return Ok((
            StatusCode::OK,
            Json(serde_json::json!({
                "requires_2fa": true,
                "challenge_token": challenge_token
            })),
        )
            .into_response());
    }

    issue_login_response(&state, &headers, &user).await
}

async fn verify_two_fa_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<TwoFaVerifyRequest>,
) -> AppResult<Response> {
    let ip = extract_client_ip(&headers);
    let key = format!("2fa:{}", ip.as_deref().unwrap_or("direct"));
    if let Err(retry_after_secs) = state.rate_limiter.check_and_record(&key) {
        return Err(AppError::RateLimited {
            message: "Too many 2FA attempts. Please wait before trying again.".to_string(),
            retry_after_secs,
        });
    }

    let pending = {
        let guard = state
            .two_fa_challenges
            .lock()
            .map_err(|_| AppError::Internal("challenge lock poisoned".to_string()))?;
        guard.get(payload.challenge_token.trim()).cloned()
    };

    let Some(pending) = pending else {
        return Err(AppError::Unauthorized(
            "2FA challenge expired or invalid.".to_string(),
        ));
    };

    if Instant::now() > pending.expires_at {
        return Err(AppError::Unauthorized("2FA challenge expired.".to_string()));
    }

    let user = sqlx::query_as::<_, LoginUserRow>(
        "SELECT id, username, email, password_hash, role, global_permissions, totp_secret, totp_enabled, recovery_codes_json, is_active
         FROM users WHERE id = ?",
    )
    .bind(&pending.user_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Unauthorized("Account not found.".to_string()))?;

    let mut verified = false;
    if let Some(secret) = &user.totp_secret
        && verify_totp_code(secret, &user.username, &payload.code)
    {
        verified = true;
    }

    if !verified
        && let Some(ref codes_json) = user.recovery_codes_json
    {
        let stored_hashes: Vec<String> = serde_json::from_str(codes_json).unwrap_or_default();
        if let Some(remaining) = consume_recovery_code(&payload.code, &stored_hashes) {
            verified = true;
            let updated_json = serde_json::to_string(&remaining).unwrap_or_else(|_| "[]".into());
            sqlx::query("UPDATE users SET recovery_codes_json = ?, updated_at = ? WHERE id = ?")
                .bind(updated_json)
                .bind(Utc::now().to_rfc3339())
                .bind(&user.id)
                .execute(&state.db)
                .await?;
        }
    }

    if !verified {
        return Err(AppError::Unauthorized(
            "Invalid verification or recovery code.".to_string(),
        ));
    }

    state.rate_limiter.clear_key(&key);
    if let Ok(mut guard) = state.two_fa_challenges.lock() {
        guard.remove(payload.challenge_token.trim());
    }

    issue_login_response(&state, &headers, &user).await
}

async fn issue_login_response(
    state: &AppState,
    headers: &HeaderMap,
    user: &LoginUserRow,
) -> AppResult<Response> {
    let ip = extract_client_ip(headers);
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let (_, raw_token) = create_session(&state.db, &user.id, ip.clone(), ua).await?;

    record_audit(
        &state.db,
        Some(&user.id),
        &user.username,
        "auth.login",
        Some("user"),
        Some(&user.id),
        None,
        ip.as_deref(),
    )
    .await;

    let secure = request_is_https(headers, state.config.cookie_secure);
    let cookie = build_session_cookie(raw_token, secure);
    let global_permissions: Vec<String> =
        serde_json::from_str(&user.global_permissions).unwrap_or_default();
    let role = Role::parse(&user.role).unwrap_or(Role::SubUser);

    Ok((
        StatusCode::OK,
        [(header::SET_COOKIE, cookie.to_string())],
        Json(serde_json::json!({
            "requires_2fa": false,
            "user": UserProfileResponse {
                id: user.id.clone(),
                username: user.username.clone(),
                email: user.email.clone(),
                role,
                global_permissions,
                totp_enabled: user.totp_enabled != 0,
            }
        })),
    )
        .into_response())
}

async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
) -> AppResult<Response> {
    revoke_session_by_id(&state.db, &auth_user.session_id, &auth_user.id).await?;
    let secure = request_is_https(&headers, state.config.cookie_secure);
    let cookie = build_clear_cookie(secure);

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "auth.logout",
        None,
        None,
        None,
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok((
        StatusCode::OK,
        [(header::SET_COOKIE, cookie.to_string())],
        Json(serde_json::json!({ "ok": true })),
    )
        .into_response())
}

async fn me(auth_user: AuthUser) -> AppResult<Json<UserProfileResponse>> {
    let perms = auth_user
        .global_permissions
        .iter()
        .filter_map(|p| serde_json::to_value(p).ok()?.as_str().map(str::to_string))
        .collect();

    Ok(Json(UserProfileResponse {
        id: auth_user.id,
        username: auth_user.username,
        email: auth_user.email,
        role: auth_user.role,
        global_permissions: perms,
        totp_enabled: auth_user.totp_enabled,
    }))
}

async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Json(payload): Json<ChangePasswordRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let row: (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = ?")
        .bind(&auth_user.id)
        .fetch_one(&state.db)
        .await?;

    if !verify_password(&payload.current_password, &row.0) {
        return Err(AppError::Unauthorized(
            "Current password is incorrect.".to_string(),
        ));
    }

    validate_password_policy(&payload.new_password)?;
    let new_hash = hash_password(&payload.new_password)?;
    sqlx::query("UPDATE users SET password_hash = ?, updated_at = ? WHERE id = ?")
        .bind(new_hash)
        .bind(Utc::now().to_rfc3339())
        .bind(&auth_user.id)
        .execute(&state.db)
        .await?;

    revoke_other_sessions(&state.db, &auth_user.id, &auth_user.session_id).await?;
    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "auth.password_changed",
        Some("user"),
        Some(&auth_user.id),
        None,
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn list_sessions(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let sessions = list_user_sessions(&state.db, &auth_user.id).await?;
    Ok(Json(serde_json::json!({
        "current_session_id": auth_user.session_id,
        "sessions": sessions
    })))
}

async fn delete_session(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(session_id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    if session_id == auth_user.session_id {
        return Err(AppError::BadRequest(
            "Use logout to terminate your active session.".to_string(),
        ));
    }
    let deleted = revoke_session_by_id(&state.db, &session_id, &auth_user.id).await?;
    if !deleted {
        return Err(AppError::NotFound("Session not found.".to_string()));
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn enroll_two_fa(
    State(state): State<AppState>,
    auth_user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    if auth_user.totp_enabled {
        return Err(AppError::Conflict(
            "Two-factor authentication is already active.".to_string(),
        ));
    }

    let enrollment = generate_enrollment(&auth_user.username)?;
    sqlx::query("UPDATE users SET totp_secret = ?, updated_at = ? WHERE id = ?")
        .bind(&enrollment.secret_base32)
        .bind(Utc::now().to_rfc3339())
        .bind(&auth_user.id)
        .execute(&state.db)
        .await?;

    Ok(Json(serde_json::json!({
        "secret": enrollment.secret_base32,
        "otpauth_url": enrollment.otpauth_url,
        "qr_base64": enrollment.qr_base64
    })))
}

async fn confirm_two_fa(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Json(payload): Json<ConfirmTwoFaRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let row: (Option<String>, i64) =
        sqlx::query_as("SELECT totp_secret, totp_enabled FROM users WHERE id = ?")
            .bind(&auth_user.id)
            .fetch_one(&state.db)
            .await?;

    if row.1 != 0 {
        return Err(AppError::Conflict("2FA is already enabled.".to_string()));
    }

    let secret = row.0.ok_or_else(|| {
        AppError::BadRequest("Start 2FA enrollment before confirming.".to_string())
    })?;

    if !verify_totp_code(&secret, &auth_user.username, &payload.code) {
        return Err(AppError::Unauthorized("Invalid 6-digit code.".to_string()));
    }

    let (plain_codes, hashed_codes) = generate_recovery_codes()?;
    let codes_json = serde_json::to_string(&hashed_codes).unwrap_or_else(|_| "[]".into());
    sqlx::query(
        "UPDATE users SET totp_enabled = 1, recovery_codes_json = ?, updated_at = ? WHERE id = ?",
    )
    .bind(codes_json)
    .bind(Utc::now().to_rfc3339())
    .bind(&auth_user.id)
    .execute(&state.db)
    .await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "auth.2fa_enabled",
        Some("user"),
        Some(&auth_user.id),
        None,
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({
        "enabled": true,
        "recovery_codes": plain_codes
    })))
}

async fn disable_two_fa(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Json(payload): Json<DisableTwoFaRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let row: (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = ?")
        .bind(&auth_user.id)
        .fetch_one(&state.db)
        .await?;

    if !verify_password(&payload.password, &row.0) {
        return Err(AppError::Unauthorized("Password is incorrect.".to_string()));
    }

    sqlx::query(
        "UPDATE users SET totp_enabled = 0, totp_secret = NULL, recovery_codes_json = NULL, updated_at = ? WHERE id = ?",
    )
    .bind(Utc::now().to_rfc3339())
    .bind(&auth_user.id)
    .execute(&state.db)
    .await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "auth.2fa_disabled",
        Some("user"),
        Some(&auth_user.id),
        None,
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "enabled": false })))
}

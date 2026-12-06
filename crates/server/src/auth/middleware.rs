use axum::body::Body;
use axum::extract::FromRequestParts;
use axum::http::header::{COOKIE, HOST, ORIGIN, REFERER};
use axum::http::request::Parts;
use axum::http::{HeaderValue, Method, Request, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use cookie::Cookie;
use std::collections::HashSet;

use crate::auth::rbac::{ActorSubject, GlobalPermission, Role};
use crate::auth::session::{lookup_session_user_id, SESSION_COOKIE_NAME};
use crate::error::AppError;
use crate::settings::load_panel_settings;
use crate::AppState;

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub role: Role,
    pub global_permissions: HashSet<GlobalPermission>,
    pub totp_enabled: bool,
    pub session_id: String,
}

impl AuthUser {
    pub fn as_actor(&self) -> ActorSubject {
        ActorSubject {
            id: self.id.clone(),
            role: self.role,
            global_permissions: self.global_permissions.clone(),
        }
    }
}

#[derive(sqlx::FromRow)]
struct UserAuthRow {
    id: String,
    username: String,
    email: Option<String>,
    role: String,
    global_permissions: String,
    totp_enabled: i64,
    is_active: i64,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let cookie_header = parts
            .headers
            .get(COOKIE)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| AppError::Unauthorized("Authentication required.".to_string()))?;

        let raw_token = cookie_header
            .split(';')
            .filter_map(|part| Cookie::parse(part.trim()).ok())
            .find(|c| c.name() == SESSION_COOKIE_NAME)
            .map(|c| c.value().to_string())
            .ok_or_else(|| AppError::Unauthorized("Session cookie missing.".to_string()))?;

        let settings = load_panel_settings(&state.db, &state.config).await;
        let passive = parts
            .headers
            .get("x-obsidiandeck-passive")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v == "1");

        let (session_id, user_id) = lookup_session_user_id(
            &state.db,
            &raw_token,
            settings.session_idle_timeout_minutes,
            !passive,
        )
        .await?
        .ok_or_else(|| {
            AppError::Unauthorized("Session expired or timed out due to inactivity.".to_string())
        })?;

        let row = sqlx::query_as::<_, UserAuthRow>(
            "SELECT id, username, email, role, global_permissions, totp_enabled, is_active
             FROM users WHERE id = ?",
        )
        .bind(&user_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::Unauthorized("Account no longer exists.".to_string()))?;

        if row.is_active == 0 {
            return Err(AppError::Forbidden("Account has been disabled.".to_string()));
        }

        let role = Role::parse(&row.role)
            .ok_or_else(|| AppError::Internal("invalid stored user role".to_string()))?;

        let perms: Vec<GlobalPermission> =
            serde_json::from_str(&row.global_permissions).unwrap_or_default();

        Ok(AuthUser {
            id: row.id,
            username: row.username,
            email: row.email,
            role,
            global_permissions: perms.into_iter().collect(),
            totp_enabled: row.totp_enabled != 0,
            session_id,
        })
    }
}

pub async fn csrf_guard(req: Request<Body>, next: Next) -> Result<Response, AppError> {
    let method = req.method().clone();
    let is_mutating = matches!(
        method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if !is_mutating {
        return Ok(next.run(req).await);
    }

    let x_req = req
        .headers()
        .get("x-requested-with")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if x_req != "ObsidianDeck" {
        return Err(AppError::Forbidden(
            "Missing or invalid CSRF header (X-Requested-With).".to_string(),
        ));
    }

    if let Some(host) = req.headers().get(HOST).and_then(|v| v.to_str().ok()) {
        if let Some(origin) = req.headers().get(ORIGIN).and_then(|v| v.to_str().ok()) {
            if !origin_matches_host(origin, host) {
                return Err(AppError::Forbidden(
                    "Cross-origin mutating request rejected.".to_string(),
                ));
            }
        } else if let Some(referer) = req.headers().get(REFERER).and_then(|v| v.to_str().ok()) {
            if !origin_matches_host(referer, host) {
                return Err(AppError::Forbidden(
                    "Cross-origin referer rejected.".to_string(),
                ));
            }
        }
    }

    Ok(next.run(req).await)
}

fn origin_matches_host(origin_or_referer: &str, host_header: &str) -> bool {
    let without_scheme = origin_or_referer
        .strip_prefix("https://")
        .or_else(|| origin_or_referer.strip_prefix("http://"))
        .unwrap_or(origin_or_referer);
    let authority = without_scheme.split('/').next().unwrap_or("");
    authority.eq_ignore_ascii_case(host_header)
}

pub async fn security_headers(req: Request<Body>, next: Next) -> Response {
    let mut response = next.run(req).await;
    let is_server_error = response.status() == StatusCode::INTERNAL_SERVER_ERROR;
    let headers = response.headers_mut();
    headers.insert(
        axum::http::header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        axum::http::header::X_FRAME_OPTIONS,
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        axum::http::header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    // Allows self scripts plus the single FOUC theme script hash in index.html; blocks third-party injection.
    headers.insert(
        axum::http::header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; font-src 'self' data:; connect-src 'self' ws: wss:; frame-ancestors 'none'; base-uri 'self'",
        ),
    );
    if is_server_error {
        headers.insert(
            axum::http::header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        );
    }
    response
}

pub fn extract_client_ip(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
}

pub fn request_is_https(headers: &axum::http::HeaderMap, fallback_secure: bool) -> bool {
    if fallback_secure {
        return true;
    }
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("https"))
}

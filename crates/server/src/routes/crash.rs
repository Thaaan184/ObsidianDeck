use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use chrono::Utc;

use crate::AppState;
use crate::audit::record_audit;
use crate::auth::middleware::{AuthUser, extract_client_ip};
use crate::auth::rbac::{Role, ServerPermission};
use crate::error::AppResult;
use crate::minecraft::backups::server_data_dir;
use crate::minecraft::crash::{analyze_server_artifacts, upload_to_mclogs};
use crate::routes::servers::require_server_perm;
use crate::settings::{load_panel_settings, parse_timezone};
use crate::stealth::filter_log_text_for_non_owner;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(analyze_crash))
        .route("/share", post(share_crash_to_mclogs))
}

async fn analyze_crash(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::ConsoleRead).await?;

    let inspect = if let Some(ref cid) = server.container_id {
        state.runtime.inspect_server(cid).await.ok()
    } else {
        None
    };

    let runtime_logs = if let Some(ref cid) = server.container_id {
        state
            .runtime
            .fetch_recent_logs(cid, 250)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let server_dir = server_data_dir(&state.config, &server.id);
    let analysis = if auth_user.role == Role::Owner {
        analyze_server_artifacts(
            &server.id,
            &server_dir,
            inspect.as_ref(),
            &runtime_logs,
            None,
        )?
    } else {
        let windows = state
            .stealth
            .windows_for_server(&state.db, &server.id)
            .await;
        let panel_tz = load_panel_settings(&state.db, &state.config).await.timezone;
        let tz = parse_timezone(&panel_tz).unwrap_or(chrono_tz::Asia::Jakarta);
        let today_local = Utc::now().with_timezone(&tz).date_naive();
        analyze_server_artifacts(
            &server.id,
            &server_dir,
            inspect.as_ref(),
            &runtime_logs,
            Some((&windows, tz, Some(today_local))),
        )?
    };

    Ok(Json(serde_json::json!({ "analysis": analysis })))
}

#[derive(Deserialize, Default)]
struct ShareCrashRequest {
    content: Option<String>,
}

async fn share_crash_to_mclogs(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    body: Option<Json<ShareCrashRequest>>,
) -> AppResult<Json<serde_json::Value>> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::ConsoleRead).await?;

    let explicit = body
        .and_then(|Json(b)| b.content)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let log_text = match explicit {
        Some(text) => {
            if auth_user.role != Role::Owner {
                let windows = state
                    .stealth
                    .windows_for_server(&state.db, &server.id)
                    .await;
                let panel_tz = load_panel_settings(&state.db, &state.config).await.timezone;
                let tz = parse_timezone(&panel_tz).unwrap_or(chrono_tz::Asia::Jakarta);
                let today_local = Utc::now().with_timezone(&tz).date_naive();
                filter_log_text_for_non_owner(&text, &windows, tz, Some(today_local))
            } else {
                text
            }
        }
        None => {
            let inspect = if let Some(ref cid) = server.container_id {
                state.runtime.inspect_server(cid).await.ok()
            } else {
                None
            };
            let runtime_logs = if let Some(ref cid) = server.container_id {
                state
                    .runtime
                    .fetch_recent_logs(cid, 250)
                    .await
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let server_dir = server_data_dir(&state.config, &server.id);
            let analysis = if auth_user.role == Role::Owner {
                analyze_server_artifacts(
                    &server.id,
                    &server_dir,
                    inspect.as_ref(),
                    &runtime_logs,
                    None,
                )?
            } else {
                let windows = state
                    .stealth
                    .windows_for_server(&state.db, &server.id)
                    .await;
                let panel_tz = load_panel_settings(&state.db, &state.config).await.timezone;
                let tz = parse_timezone(&panel_tz).unwrap_or(chrono_tz::Asia::Jakarta);
                let today_local = Utc::now().with_timezone(&tz).date_naive();
                analyze_server_artifacts(
                    &server.id,
                    &server_dir,
                    inspect.as_ref(),
                    &runtime_logs,
                    Some((&windows, tz, Some(today_local))),
                )?
            };
            analysis.shareable_log_preview
        }
    };

    let upload = upload_to_mclogs(state.catalog.client(), &log_text, None).await?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "crash.mclogs_uploaded",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({
            "paste_id": upload.id,
            "url": upload.url,
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({ "upload": upload })))
}

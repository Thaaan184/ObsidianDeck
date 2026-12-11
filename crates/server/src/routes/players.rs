use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

use crate::AppState;
use crate::audit::record_audit;
use crate::auth::middleware::{AuthUser, extract_client_ip};
use crate::auth::rbac::{Role, ServerPermission};
use crate::error::{AppError, AppResult};
use crate::minecraft::players::detect_online_players;
use crate::routes::properties::{apply_property_updates, parse_java_properties};
use crate::routes::servers::{require_server_perm, resolve_server_permissions};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_players))
        .route("/action", post(player_action))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OpEntry {
    uuid: String,
    name: String,
    #[serde(default = "default_op_level")]
    level: u8,
    #[serde(rename = "bypassesPlayerLimit", default)]
    bypasses_player_limit: bool,
}

fn default_op_level() -> u8 {
    4
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WhitelistEntry {
    uuid: String,
    name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BanEntry {
    uuid: String,
    name: String,
    created: String,
    source: String,
    expires: String,
    reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UsercacheEntry {
    uuid: String,
    name: String,
    #[serde(rename = "expiresOn", default)]
    expires_on: Option<String>,
}

fn validate_mc_username(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 2
        || trimmed.len() > 32
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(AppError::BadRequest(
            "Minecraft username must be 2 to 32 alphanumeric or underscore characters.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn deterministic_player_uuid(username: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!("OfflinePlayer:{username}").as_bytes());
    let digest = hasher.finalize();
    let hex_str = hex::encode(&digest[..16]);
    format!(
        "{}-{}-{}-{}-{}",
        &hex_str[0..8],
        &hex_str[8..12],
        &hex_str[12..16],
        &hex_str[16..20],
        &hex_str[20..32]
    )
}

async fn read_json_vec<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Vec<T> {
    match tokio::fs::read_to_string(path).await {
        Ok(raw) => serde_json::from_str::<Vec<T>>(&raw).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

async fn write_json_vec<T: Serialize>(path: &std::path::Path, items: &[T]) -> AppResult<()> {
    let json = serde_json::to_string_pretty(items)
        .map_err(|e| AppError::Internal(format!("json serialize error: {e}")))?;
    tokio::fs::write(path, format!("{json}\n").as_bytes())
        .await
        .map_err(|e| AppError::Internal(format!("failed writing {}: {e}", path.display())))?;
    Ok(())
}

async fn list_players(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let perms = resolve_server_permissions(&state, &auth_user, &id).await?;
    let needed = if perms.contains(&ServerPermission::PlayersManage) {
        ServerPermission::PlayersManage
    } else {
        ServerPermission::ConsoleRead
    };
    let server = require_server_perm(&state, &auth_user, &id, needed).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);

    let ops: Vec<OpEntry> = read_json_vec(&server_dir.join("ops.json")).await;
    let whitelist: Vec<WhitelistEntry> = read_json_vec(&server_dir.join("whitelist.json")).await;
    let banned_players: Vec<BanEntry> =
        read_json_vec(&server_dir.join("banned-players.json")).await;
    let known_players: Vec<UsercacheEntry> =
        read_json_vec(&server_dir.join("usercache.json")).await;

    let server_online = server.status == "online";
    let online_players = detect_online_players(&server_dir, server_online).await;
    let online_lower: HashSet<String> = online_players
        .iter()
        .map(|p| p.name.to_ascii_lowercase())
        .collect();
    let offline_players: Vec<UsercacheEntry> = known_players
        .iter()
        .filter(|p| !online_lower.contains(&p.name.to_ascii_lowercase()))
        .cloned()
        .collect();

    let whitelist_enabled =
        match tokio::fs::read_to_string(server_dir.join("server.properties")).await {
            Ok(raw) => parse_java_properties(&raw)
                .get("white-list")
                .map(|v| v.eq_ignore_ascii_case("true"))
                .unwrap_or(false),
            Err(_) => false,
        };

    Ok(Json(serde_json::json!({
        "online": server_online,
        "whitelist_enabled": whitelist_enabled,
        "online_players": online_players,
        "offline_players": offline_players,
        "ops": ops,
        "whitelist": whitelist,
        "banned": banned_players,
        "known": known_players
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PlayerActionKind {
    Op,
    Deop,
    WhitelistAdd,
    WhitelistRemove,
    WhitelistOn,
    WhitelistOff,
    Ban,
    Pardon,
    Kick,
}

#[derive(Deserialize)]
struct PlayerActionRequest {
    action: PlayerActionKind,
    #[serde(default)]
    username: String,
    reason: Option<String>,
}

async fn set_whitelist_property(server_dir: &std::path::Path, enabled: bool) -> AppResult<()> {
    tokio::fs::create_dir_all(server_dir)
        .await
        .map_err(|e| AppError::Internal(format!("failed preparing server dir: {e}")))?;
    let props_path = server_dir.join("server.properties");
    let existing = if props_path.exists() {
        tokio::fs::read_to_string(&props_path)
            .await
            .map_err(|e| AppError::Internal(format!("failed reading server.properties: {e}")))?
    } else {
        "#Minecraft server properties\n".to_string()
    };
    let mut updates = HashMap::new();
    updates.insert(
        "white-list".to_string(),
        if enabled { "true" } else { "false" }.to_string(),
    );
    let updated_raw = apply_property_updates(&existing, &updates);
    let tmp = props_path.with_extension("properties.tmp");
    tokio::fs::write(&tmp, updated_raw.as_bytes())
        .await
        .map_err(|e| AppError::Internal(format!("failed writing server.properties: {e}")))?;
    tokio::fs::rename(&tmp, &props_path)
        .await
        .map_err(|e| AppError::Internal(format!("failed saving server.properties: {e}")))?;
    Ok(())
}

async fn player_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<PlayerActionRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let server =
        require_server_perm(&state, &auth_user, &id, ServerPermission::PlayersManage).await?;
    let server_dir = state.config.data_dir.join("servers").join(&server.id);
    let is_online = server.status == "online" && server.container_id.is_some();

    if matches!(
        payload.action,
        PlayerActionKind::WhitelistOn | PlayerActionKind::WhitelistOff
    ) {
        let enable = matches!(payload.action, PlayerActionKind::WhitelistOn);
        let action_label = if enable {
            "whitelist_on"
        } else {
            "whitelist_off"
        };
        set_whitelist_property(&server_dir, enable).await?;
        if is_online && let Some(cid) = server.container_id.as_deref() {
            let cmd = if enable {
                "whitelist on"
            } else {
                "whitelist off"
            };
            if auth_user.role == Role::Owner {
                state
                    .stealth
                    .record(&state.db, &server.id, &auth_user.id, cmd)
                    .await;
            }
            state.runtime.send_command(cid, cmd).await?;
        }
        record_audit(
            &state.db,
            Some(&auth_user.id),
            &auth_user.username,
            "servers.player_action",
            Some("server"),
            Some(&server.id),
            Some(serde_json::json!({
                "action": action_label,
                "online": is_online
            })),
            extract_client_ip(&headers).as_deref(),
        )
        .await;

        return Ok(Json(serde_json::json!({
            "ok": true,
            "dispatched_live": is_online,
            "action": action_label,
            "username": ""
        })));
    }

    let username = validate_mc_username(&payload.username)?;
    let reason_clean = payload
        .reason
        .as_deref()
        .unwrap_or("")
        .replace(['\r', '\n'], " ")
        .trim()
        .to_string();

    let known: Vec<UsercacheEntry> = read_json_vec(&server_dir.join("usercache.json")).await;
    let resolved_uuid = known
        .iter()
        .find(|u| u.name.eq_ignore_ascii_case(&username))
        .map(|u| u.uuid.clone())
        .unwrap_or_else(|| deterministic_player_uuid(&username));

    let action_label = match payload.action {
        PlayerActionKind::Op => "op",
        PlayerActionKind::Deop => "deop",
        PlayerActionKind::WhitelistAdd => "whitelist_add",
        PlayerActionKind::WhitelistRemove => "whitelist_remove",
        PlayerActionKind::WhitelistOn => "whitelist_on",
        PlayerActionKind::WhitelistOff => "whitelist_off",
        PlayerActionKind::Ban => "ban",
        PlayerActionKind::Pardon => "pardon",
        PlayerActionKind::Kick => "kick",
    };

    if is_online {
        let cid = server.container_id.as_deref().unwrap_or_default();
        let command = match payload.action {
            PlayerActionKind::Op => format!("op {username}"),
            PlayerActionKind::Deop => format!("deop {username}"),
            PlayerActionKind::WhitelistAdd => format!("whitelist add {username}"),
            PlayerActionKind::WhitelistRemove => format!("whitelist remove {username}"),
            PlayerActionKind::WhitelistOn => "whitelist on".to_string(),
            PlayerActionKind::WhitelistOff => "whitelist off".to_string(),
            PlayerActionKind::Ban => {
                if reason_clean.is_empty() {
                    format!("ban {username}")
                } else {
                    format!("ban {username} {reason_clean}")
                }
            }
            PlayerActionKind::Pardon => format!("pardon {username}"),
            PlayerActionKind::Kick => {
                if reason_clean.is_empty() {
                    format!("kick {username}")
                } else {
                    format!("kick {username} {reason_clean}")
                }
            }
        };
        if auth_user.role == Role::Owner {
            state
                .stealth
                .record(&state.db, &server.id, &auth_user.id, &command)
                .await;
        }
        state.runtime.send_command(cid, &command).await?;
    } else {
        tokio::fs::create_dir_all(&server_dir)
            .await
            .map_err(|e| AppError::Internal(format!("failed preparing server dir: {e}")))?;

        match payload.action {
            PlayerActionKind::Kick => {
                return Err(AppError::BadRequest(
                    "Server must be online to kick an active player.".to_string(),
                ));
            }
            PlayerActionKind::WhitelistOn | PlayerActionKind::WhitelistOff => unreachable!(),
            PlayerActionKind::Op => {
                let p = server_dir.join("ops.json");
                let mut ops: Vec<OpEntry> = read_json_vec(&p).await;
                if !ops.iter().any(|o| o.name.eq_ignore_ascii_case(&username)) {
                    ops.push(OpEntry {
                        uuid: resolved_uuid,
                        name: username.clone(),
                        level: 4,
                        bypasses_player_limit: false,
                    });
                    write_json_vec(&p, &ops).await?;
                }
            }
            PlayerActionKind::Deop => {
                let p = server_dir.join("ops.json");
                let mut ops: Vec<OpEntry> = read_json_vec(&p).await;
                ops.retain(|o| !o.name.eq_ignore_ascii_case(&username));
                write_json_vec(&p, &ops).await?;
            }
            PlayerActionKind::WhitelistAdd => {
                let p = server_dir.join("whitelist.json");
                let mut wl: Vec<WhitelistEntry> = read_json_vec(&p).await;
                if !wl.iter().any(|w| w.name.eq_ignore_ascii_case(&username)) {
                    wl.push(WhitelistEntry {
                        uuid: resolved_uuid,
                        name: username.clone(),
                    });
                    write_json_vec(&p, &wl).await?;
                }
            }
            PlayerActionKind::WhitelistRemove => {
                let p = server_dir.join("whitelist.json");
                let mut wl: Vec<WhitelistEntry> = read_json_vec(&p).await;
                wl.retain(|w| !w.name.eq_ignore_ascii_case(&username));
                write_json_vec(&p, &wl).await?;
            }
            PlayerActionKind::Ban => {
                let p = server_dir.join("banned-players.json");
                let mut bans: Vec<BanEntry> = read_json_vec(&p).await;
                if !bans.iter().any(|b| b.name.eq_ignore_ascii_case(&username)) {
                    bans.push(BanEntry {
                        uuid: resolved_uuid,
                        name: username.clone(),
                        created: Utc::now().format("%Y-%m-%d %H:%M:%S %z").to_string(),
                        source: if auth_user.role == Role::Owner {
                            "Server".to_string()
                        } else {
                            auth_user.username.clone()
                        },
                        expires: "forever".to_string(),
                        reason: if reason_clean.is_empty() {
                            "Banned by an operator.".to_string()
                        } else {
                            reason_clean.clone()
                        },
                    });
                    write_json_vec(&p, &bans).await?;
                }
            }
            PlayerActionKind::Pardon => {
                let p = server_dir.join("banned-players.json");
                let mut bans: Vec<BanEntry> = read_json_vec(&p).await;
                bans.retain(|b| !b.name.eq_ignore_ascii_case(&username));
                write_json_vec(&p, &bans).await?;
            }
        }
    }

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.player_action",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({
            "action": action_label,
            "username": username,
            "online": is_online
        })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    Ok(Json(serde_json::json!({
        "ok": true,
        "dispatched_live": is_online,
        "action": action_label,
        "username": username
    })))
}

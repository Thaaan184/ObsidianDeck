use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

use crate::audit::record_audit;
use crate::auth::middleware::{extract_client_ip, AuthUser};
use crate::auth::rbac::ServerPermission;
use crate::error::{AppError, AppResult};
use crate::routes::servers::{resolve_server_permissions, require_server_perm};
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(get_properties).put(put_properties))
}

async fn get_properties(
    State(state): State<AppState>,
    auth_user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let perms = resolve_server_permissions(&state, &auth_user, &id).await?;
    let needed = if perms.contains(&ServerPermission::ConfigEdit) {
        ServerPermission::ConfigEdit
    } else {
        ServerPermission::FilesRead
    };
    let server = require_server_perm(&state, &auth_user, &id, needed).await?;
    let path = state
        .config
        .data_dir
        .join("servers")
        .join(&server.id)
        .join("server.properties");

    if !path.exists() {
        return Ok(Json(serde_json::json!({
            "exists": false,
            "properties": {},
            "raw": ""
        })));
    }

    let raw = tokio::fs::read_to_string(&path)
        .await
        .map_err(|e| AppError::Internal(format!("failed reading server.properties: {e}")))?;
    let properties = parse_java_properties(&raw);

    Ok(Json(serde_json::json!({
        "exists": true,
        "properties": properties,
        "raw": raw
    })))
}

#[derive(Deserialize)]
struct UpdatePropertiesRequest {
    updates: HashMap<String, String>,
}

async fn put_properties(
    State(state): State<AppState>,
    headers: HeaderMap,
    auth_user: AuthUser,
    Path(id): Path<String>,
    Json(payload): Json<UpdatePropertiesRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let server = require_server_perm(&state, &auth_user, &id, ServerPermission::ConfigEdit).await?;
    let path = state
        .config
        .data_dir
        .join("servers")
        .join(&server.id)
        .join("server.properties");

    let existing = if path.exists() {
        tokio::fs::read_to_string(&path)
            .await
            .map_err(|e| AppError::Internal(format!("failed reading server.properties: {e}")))?
    } else {
        "#Minecraft server properties\n".to_string()
    };

    for key in payload.updates.keys() {
        if key.trim().is_empty() || key.contains(['=', '\n', '\r', '#']) {
            return Err(AppError::BadRequest(format!("Invalid property key '{key}'.")));
        }
    }

    let updated_raw = apply_property_updates(&existing, &payload.updates);
    let tmp = path.with_extension("properties.tmp");
    tokio::fs::write(&tmp, updated_raw.as_bytes())
        .await
        .map_err(|e| AppError::Internal(format!("failed writing server.properties: {e}")))?;
    tokio::fs::rename(&tmp, &path)
        .await
        .map_err(|e| AppError::Internal(format!("failed saving server.properties: {e}")))?;

    record_audit(
        &state.db,
        Some(&auth_user.id),
        &auth_user.username,
        "servers.properties_updated",
        Some("server"),
        Some(&server.id),
        Some(serde_json::json!({ "keys": payload.updates.keys().collect::<Vec<_>>() })),
        extract_client_ip(&headers).as_deref(),
    )
    .await;

    let properties = parse_java_properties(&updated_raw);
    Ok(Json(serde_json::json!({
        "exists": true,
        "properties": properties
    })))
}

pub fn parse_java_properties(raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in raw.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().to_string();
            if !key.is_empty() {
                map.insert(key, unescape_java_property_value(v.trim_end_matches('\r')));
            }
        }
    }
    map
}

pub fn apply_property_updates(raw: &str, updates: &HashMap<String, String>) -> String {
    let mut remaining: BTreeMap<String, String> = updates
        .iter()
        .map(|(k, v)| (k.trim().to_string(), v.clone()))
        .collect();
    let mut out_lines = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim_start();
        if !trimmed.is_empty()
            && !trimmed.starts_with('#')
            && !trimmed.starts_with('!')
            && let Some((k, _)) = trimmed.split_once('=')
        {
            let key = k.trim();
            if let Some(new_val) = remaining.remove(key) {
                out_lines.push(format!("{key}={}", escape_java_property_value(&new_val)));
                continue;
            }
        }
        out_lines.push(line.trim_end_matches('\r').to_string());
    }

    for (key, val) in remaining {
        out_lines.push(format!("{key}={}", escape_java_property_value(&val)));
    }

    let mut result = out_lines.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

pub fn escape_java_property_value(raw: &str) -> String {
    let clean = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(clean.len());
    for ch in clean.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7E => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

pub fn unescape_java_property_value(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                'n' => {
                    out.push('\n');
                    i += 2;
                    continue;
                }
                'r' => {
                    i += 2;
                    continue;
                }
                't' => {
                    out.push('\t');
                    i += 2;
                    continue;
                }
                '\\' => {
                    out.push('\\');
                    i += 2;
                    continue;
                }
                'u' if i + 5 < chars.len() => {
                    let hex_str: String = chars[i + 2..i + 6].iter().collect();
                    if let Ok(code) = u32::from_str_radix(&hex_str, 16)
                        && let Some(ch) = char::from_u32(code)
                    {
                        out.push(ch);
                        i += 6;
                        continue;
                    }
                }
                _ => {}
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_motd_section_signs_and_newlines() {
        let initial = "#Comment\nmotd=Old\npvp=false\n";
        let mut updates = HashMap::new();
        updates.insert(
            "motd".to_string(),
            "\u{00A7}4\u{00A7}lDIMARI AJE CUYY\n\u{00A7}7DeceasedCraft v5.5.5".to_string(),
        );
        updates.insert("pvp".to_string(), "true".to_string());
        updates.insert("online-mode".to_string(), "false".to_string());

        let updated = apply_property_updates(initial, &updates);
        assert!(updated.contains("#Comment"));
        assert!(updated.contains("motd=\\u00A74\\u00A7lDIMARI AJE CUYY\\n\\u00A77DeceasedCraft v5.5.5"));
        assert!(updated.contains("pvp=true"));
        assert!(updated.contains("online-mode=false"));

        let parsed = parse_java_properties(&updated);
        assert_eq!(
            parsed.get("motd").map(String::as_str),
            Some("\u{00A7}4\u{00A7}lDIMARI AJE CUYY\n\u{00A7}7DeceasedCraft v5.5.5")
        );
        assert_eq!(parsed.get("pvp").map(String::as_str), Some("true"));
    }
}

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OnlinePlayerEntry {
    pub name: String,
    pub uuid: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UsercacheItem {
    uuid: String,
    name: String,
}

fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1B && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            let mut j = i + 2;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b';') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'm' {
                i = j + 1;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_valid_player_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() >= 2
        && token.len() <= 32
        && !token.starts_with('<')
        && !token.starts_with('[')
        && token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn extract_log_payload(clean_line: &str) -> Option<&str> {
    let idx = clean_line.find("]: ")?;
    Some(clean_line[idx + 3..].trim())
}

/// Parses `There are X of a max of Y players online: Alice, Bob` lines.
pub fn parse_list_command_output(lines: &[String]) -> Option<Vec<String>> {
    for line in lines.iter().rev() {
        let clean = strip_ansi_codes(line);
        let payload = extract_log_payload(&clean).unwrap_or(clean.trim());
        if let Some(rest) = payload.strip_prefix("There are ")
            && let Some((_, tail)) = rest.split_once("players online:")
        {
            let count_token = rest.split_whitespace().next().unwrap_or("0");
            let count: usize = count_token.parse().unwrap_or(0);
            if count == 0 || tail.trim().is_empty() {
                return Some(Vec::new());
            }
            let names = tail
                .split(',')
                .map(str::trim)
                .filter(|n| is_valid_player_token(n))
                .map(ToString::to_string)
                .collect();
            return Some(names);
        }
    }
    None
}

/// Reconstructs currently online players from `logs/latest.log`.
pub fn parse_online_players_from_log(raw_log: &str) -> Vec<OnlinePlayerEntry> {
    let mut online_order: Vec<String> = Vec::new();
    let mut online_lower: HashSet<String> = HashSet::new();
    let mut uuid_by_lower: HashMap<String, String> = HashMap::new();

    for raw_line in raw_log.lines() {
        let clean = strip_ansi_codes(raw_line);
        let Some(payload) = extract_log_payload(&clean) else {
            continue;
        };

        if payload.starts_with("Starting minecraft server version")
            || payload == "Stopping the server"
            || payload == "Stopping server"
        {
            online_order.clear();
            online_lower.clear();
            continue;
        }

        // Authenticator line: "UUID of player Notch is 069a79f4-44e9-4726-a5be-fca90e38aaf5"
        if let Some(rest) = payload.strip_prefix("UUID of player ")
            && let Some((name, uuid_part)) = rest.split_once(" is ")
        {
            let name_clean = name.trim();
            let uuid_clean = uuid_part.trim();
            if is_valid_player_token(name_clean) && !uuid_clean.is_empty() {
                uuid_by_lower.insert(name_clean.to_ascii_lowercase(), uuid_clean.to_string());
            }
            continue;
        }

        // Only match payloads starting directly with the player name token (ignores chat `<Alice> Bob joined the game`).
        if let Some(prefix) = payload.strip_suffix(" joined the game") {
            let candidate = prefix.trim();
            if is_valid_player_token(candidate) {
                let key = candidate.to_ascii_lowercase();
                if online_lower.insert(key) {
                    online_order.push(candidate.to_string());
                }
            }
            continue;
        }

        if let Some(prefix) = payload.strip_suffix(" left the game") {
            let candidate = prefix.trim();
            if is_valid_player_token(candidate) {
                let key = candidate.to_ascii_lowercase();
                if online_lower.remove(&key) {
                    online_order.retain(|p| !p.eq_ignore_ascii_case(candidate));
                }
            }
            continue;
        }

        if let Some(rest) = payload.strip_prefix("There are ")
            && let Some((_, tail)) = rest.split_once("players online:")
        {
            let count_token = rest.split_whitespace().next().unwrap_or("0");
            let count: usize = count_token.parse().unwrap_or(0);
            online_order.clear();
            online_lower.clear();
            if count > 0 {
                for name in tail.split(',').map(str::trim) {
                    if is_valid_player_token(name) {
                        let key = name.to_ascii_lowercase();
                        if online_lower.insert(key) {
                            online_order.push(name.to_string());
                        }
                    }
                }
            }
        }
    }

    online_order
        .into_iter()
        .map(|name| {
            let uuid = uuid_by_lower.get(&name.to_ascii_lowercase()).cloned();
            OnlinePlayerEntry { name, uuid }
        })
        .collect()
}

pub async fn detect_online_players(
    server_dir: &Path,
    is_server_online: bool,
) -> Vec<OnlinePlayerEntry> {
    if !is_server_online {
        return Vec::new();
    }

    let log_path = server_dir.join("logs").join("latest.log");
    let raw_log = match tokio::fs::read_to_string(&log_path).await {
        Ok(content) => content,
        Err(_) => return Vec::new(),
    };

    let mut entries = parse_online_players_from_log(&raw_log);
    if entries.is_empty() {
        return entries;
    }

    let usercache_path = server_dir.join("usercache.json");
    if let Ok(raw_cache) = tokio::fs::read_to_string(&usercache_path).await
        && let Ok(cached) = serde_json::from_str::<Vec<UsercacheItem>>(&raw_cache)
    {
        let cache_map: HashMap<String, String> = cached
            .into_iter()
            .map(|item| (item.name.to_ascii_lowercase(), item.uuid))
            .collect();
        for entry in &mut entries {
            if entry.uuid.is_none() {
                entry.uuid = cache_map.get(&entry.name.to_ascii_lowercase()).cloned();
            }
        }
    }

    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_forge_and_paper_join_leave_and_rejects_chat_spoofing() {
        let log = "\
[12:00:00] [Server thread/INFO] [minecraft/DedicatedServer]: Starting minecraft server version 1.20.1
[12:05:00] [User Authenticator #1/INFO]: UUID of player NekoMorie is 3a07f6c0-abb1-3ace-a22d-f0034cdada99
[12:05:01] [Server thread/INFO] [minecraft/DedicatedServer]: NekoMorie joined the game
[12:06:00] [Server thread/INFO]: \x1b[37mSteve joined the game\x1b[0m
[12:07:00] [Server thread/INFO]: <Steve> FakePlayer joined the game
[12:08:00] [Server thread/INFO]: <NekoMorie> Steve left the game
[12:32:25] [Server thread/INFO] [minecraft/DedicatedServer]: NekoMorie left the game
";
        let online = parse_online_players_from_log(log);
        assert_eq!(
            online,
            vec![OnlinePlayerEntry {
                name: "Steve".to_string(),
                uuid: None
            }]
        );
    }

    #[test]
    fn reconciles_list_command_and_resets_on_restart() {
        let log = "\
[10:00:00] [Server thread/INFO]: Alice joined the game
[10:05:00] [Server thread/INFO]: There are 2 of a max of 20 players online: Alice, Bob
[10:10:00] [Server thread/INFO]: Stopping the server
[10:11:00] [Server thread/INFO]: Starting minecraft server version 1.21.4
[10:12:00] [Server thread/INFO]: Charlie joined the game
";
        let online = parse_online_players_from_log(log);
        assert_eq!(
            online,
            vec![OnlinePlayerEntry {
                name: "Charlie".to_string(),
                uuid: None
            }]
        );

        let cmd_lines = vec![
            "[12:00:00] [Server thread/INFO]: There are 0 of a max of 20 players online:".to_string(),
        ];
        assert_eq!(parse_list_command_output(&cmd_lines), Some(vec![]));
    }
}

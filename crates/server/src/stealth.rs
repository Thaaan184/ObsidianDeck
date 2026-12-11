use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::RwLock;

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use sqlx::SqlitePool;
use tracing::warn;

use crate::error::{AppError, AppResult};

const MAX_CACHED_WINDOWS_PER_SERVER: usize = 512;

#[derive(Debug, Clone)]
pub struct StealthCommandWindow {
    pub command: String,
    pub issued_at: DateTime<Utc>,
}

#[derive(Default)]
pub struct StealthTracker {
    cache: RwLock<HashMap<String, Vec<StealthCommandWindow>>>,
}

impl StealthTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an Owner-issued command into the in-memory cache immediately (before
    /// dispatching to the container so live WebSocket subscribers never race) and persists it
    /// to SQLite for backlog, `logs/`, and Crash Analyzer filtering.
    pub async fn record(
        &self,
        pool: &SqlitePool,
        server_id: &str,
        actor_user_id: &str,
        command: &str,
    ) {
        let trimmed = command.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let now = Utc::now();

        if let Ok(mut guard) = self.cache.write() {
            let entry = guard.entry(server_id.to_string()).or_default();
            entry.push(StealthCommandWindow {
                command: trimmed.clone(),
                issued_at: now,
            });
            if entry.len() > MAX_CACHED_WINDOWS_PER_SERVER {
                let overflow = entry.len() - MAX_CACHED_WINDOWS_PER_SERVER;
                entry.drain(..overflow);
            }
        }

        if let Err(err) = sqlx::query(
            "INSERT INTO stealth_commands (server_id, actor_user_id, command, issued_at)
             VALUES (?, ?, ?, ?)",
        )
        .bind(server_id)
        .bind(actor_user_id)
        .bind(&trimmed)
        .bind(now.to_rfc3339())
        .execute(pool)
        .await
        {
            warn!(?err, server_id, "failed to persist stealth command record");
        }
    }

    pub async fn windows_for_server(
        &self,
        pool: &SqlitePool,
        server_id: &str,
    ) -> Vec<StealthCommandWindow> {
        if let Ok(guard) = self.cache.read()
            && let Some(cached) = guard.get(server_id)
            && !cached.is_empty()
        {
            return cached.clone();
        }

        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT command, issued_at
             FROM stealth_commands
             WHERE server_id = ?
             ORDER BY id DESC
             LIMIT ?",
        )
        .bind(server_id)
        .bind(MAX_CACHED_WINDOWS_PER_SERVER as i64)
        .fetch_all(pool)
        .await
        .unwrap_or_default();

        let mut loaded: Vec<StealthCommandWindow> = rows
            .into_iter()
            .filter_map(|(command, raw_ts)| {
                DateTime::parse_from_rfc3339(&raw_ts)
                    .ok()
                    .map(|dt| StealthCommandWindow {
                        command,
                        issued_at: dt.with_timezone(&Utc),
                    })
            })
            .collect();
        loaded.reverse();

        if let Ok(mut guard) = self.cache.write() {
            let entry = guard.entry(server_id.to_string()).or_default();
            if entry.is_empty() {
                *entry = loaded.clone();
            } else {
                return entry.clone();
            }
        }

        loaded
    }
}

#[derive(Debug, Default)]
pub struct LogFilterState {
    prev_line_hidden: bool,
}

impl LogFilterState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn should_hide(
        &mut self,
        raw_line: &str,
        windows: &[StealthCommandWindow],
        tz: Tz,
        arrival_utc: Option<DateTime<Utc>>,
        date_hint: Option<NaiveDate>,
    ) -> bool {
        if windows.is_empty() {
            self.prev_line_hidden = false;
            return false;
        }

        let clean = strip_ansi(raw_line);
        let trimmed = clean.trim();
        if trimmed.is_empty() {
            return false;
        }

        // MockRuntime or panel command echo: `[Console] > <cmd>`
        if let Some(echo_cmd) = trimmed.strip_prefix("[Console] > ").map(str::trim) {
            let matched = windows.iter().any(|w| {
                w.command.eq_ignore_ascii_case(echo_cmd)
                    && arrival_utc
                        .map(|now| (now - w.issued_at).num_seconds().abs() <= 60)
                        .unwrap_or(true)
            });
            if matched {
                self.prev_line_hidden = true;
                return true;
            }
        }

        let parsed_ts = parse_log_timestamp(trimmed);

        // Continuation line (stack/multi-line command output) right after a hidden line
        if parsed_ts.is_none() && self.prev_line_hidden && !looks_like_new_log_entry(trimmed) {
            return true;
        }

        let matched_windows: Vec<&StealthCommandWindow> = if let Some(ts) = parsed_ts {
            windows
                .iter()
                .filter(|w| {
                    timestamp_matches_window(&ts, w.issued_at, tz, date_hint, false)
                        || (timestamp_matches_window(&ts, w.issued_at, tz, date_hint, true)
                            && line_matches_explicit_command_output(trimmed, &w.command))
                })
                .collect()
        } else if let Some(now) = arrival_utc {
            windows
                .iter()
                .filter(|w| {
                    let delta_ms = (now - w.issued_at).num_milliseconds();
                    (-500..=3000).contains(&delta_ms)
                        || ((-500..=15_000).contains(&delta_ms)
                            && line_matches_explicit_command_output(trimmed, &w.command))
                })
                .collect()
        } else {
            Vec::new()
        };

        if matched_windows.is_empty() {
            self.prev_line_hidden = false;
            return false;
        }

        let hide = !is_preserved_player_or_lifecycle_line(trimmed, &matched_windows);
        self.prev_line_hidden = hide;
        hide
    }
}

pub fn filter_log_lines_for_non_owner(
    lines: &[String],
    windows: &[StealthCommandWindow],
    tz: Tz,
    date_hint: Option<NaiveDate>,
) -> Vec<String> {
    if windows.is_empty() {
        return lines.to_vec();
    }
    let mut filter = LogFilterState::new();
    lines
        .iter()
        .filter(|line| !filter.should_hide(line, windows, tz, None, date_hint))
        .cloned()
        .collect()
}

pub fn filter_log_text_for_non_owner(
    content: &str,
    windows: &[StealthCommandWindow],
    tz: Tz,
    date_hint: Option<NaiveDate>,
) -> String {
    if windows.is_empty() {
        return content.to_string();
    }
    let trailing_newline = content.ends_with('\n');
    let lines: Vec<String> = content.lines().map(ToString::to_string).collect();
    let filtered = filter_log_lines_for_non_owner(&lines, windows, tz, date_hint);
    let mut joined = filtered.join("\n");
    if trailing_newline && !joined.is_empty() {
        joined.push('\n');
    }
    joined
}

pub fn is_server_log_rel_path(rel_path: &str) -> bool {
    let normalized = rel_path.trim().replace('\\', "/").to_ascii_lowercase();
    normalized == "logs" || normalized.starts_with("logs/") || normalized == "latest.log"
}

pub fn date_hint_from_log_path(
    rel_path: &str,
    modified_utc: Option<DateTime<Utc>>,
    tz: Tz,
) -> Option<NaiveDate> {
    let normalized = rel_path.replace('\\', "/");
    let file_name = normalized.rsplit('/').next().unwrap_or("").trim();
    if file_name.len() >= 10
        && let Ok(date) = NaiveDate::parse_from_str(&file_name[..10], "%Y-%m-%d")
    {
        return Some(date);
    }
    modified_utc.map(|dt| dt.with_timezone(&tz).date_naive())
}

pub fn sanitize_log_bytes_for_non_owner(
    rel_path: &str,
    bytes: Vec<u8>,
    windows: &[StealthCommandWindow],
    tz: Tz,
    date_hint: Option<NaiveDate>,
) -> AppResult<Vec<u8>> {
    if windows.is_empty() || !is_server_log_rel_path(rel_path) {
        return Ok(bytes);
    }

    let lower = rel_path.to_ascii_lowercase();
    if lower.ends_with(".gz") {
        let mut decoder = GzDecoder::new(&bytes[..]);
        let mut text = String::new();
        if decoder.read_to_string(&mut text).is_err() {
            return Ok(bytes);
        }
        let filtered = filter_log_text_for_non_owner(&text, windows, tz, date_hint);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(filtered.as_bytes())
            .map_err(|e| AppError::Internal(format!("failed re-encoding filtered log: {e}")))?;
        return encoder
            .finish()
            .map_err(|e| AppError::Internal(format!("failed finalizing filtered log: {e}")));
    }

    if let Ok(text) = std::str::from_utf8(&bytes) {
        let filtered = filter_log_text_for_non_owner(text, windows, tz, date_hint);
        return Ok(filtered.into_bytes());
    }

    Ok(bytes)
}

#[derive(Debug, Clone, Copy)]
enum ParsedLogTimestamp {
    TimeOnly(NaiveTime),
    DateAndTime(NaiveDateTime),
}

fn parse_log_timestamp(trimmed: &str) -> Option<ParsedLogTimestamp> {
    if !trimmed.starts_with('[') {
        return None;
    }
    let close = trimmed[1..].find(']')?;
    if close > 32 {
        return None;
    }
    let inner = &trimmed[1..1 + close];

    if let Ok(time) = NaiveTime::parse_from_str(inner, "%H:%M:%S") {
        return Some(ParsedLogTimestamp::TimeOnly(time));
    }

    if inner.len() >= 18 && inner.as_bytes().get(9) == Some(&b' ') {
        let base = &inner[..18];
        if let Ok(dt) = NaiveDateTime::parse_from_str(base, "%d%b%Y %H:%M:%S") {
            return Some(ParsedLogTimestamp::DateAndTime(dt));
        }
    }

    None
}

fn timestamp_matches_window(
    parsed: &ParsedLogTimestamp,
    issued_at_utc: DateTime<Utc>,
    tz: Tz,
    date_hint: Option<NaiveDate>,
    extended: bool,
) -> bool {
    let max_forward_secs = if extended { 15 } else { 3 };
    let issued_local = issued_at_utc.with_timezone(&tz);

    match parsed {
        ParsedLogTimestamp::DateAndTime(naive_dt) => {
            if let Some(line_utc) = tz
                .from_local_datetime(naive_dt)
                .earliest()
                .map(|dt| dt.with_timezone(&Utc))
            {
                let delta = (line_utc - issued_at_utc).num_seconds();
                return (-1..=max_forward_secs).contains(&delta);
            }
            false
        }
        ParsedLogTimestamp::TimeOnly(line_time) => {
            if let Some(hint_date) = date_hint {
                let candidate_naive = hint_date.and_time(*line_time);
                if let Some(line_utc) = tz
                    .from_local_datetime(&candidate_naive)
                    .earliest()
                    .map(|dt| dt.with_timezone(&Utc))
                {
                    let delta = (line_utc - issued_at_utc).num_seconds();
                    if (-1..=max_forward_secs).contains(&delta) {
                        return true;
                    }
                }
                // Check previous day in case latest.log spans midnight
                if let Some(prev_date) = hint_date.pred_opt() {
                    let prev_naive = prev_date.and_time(*line_time);
                    if let Some(line_utc) = tz
                        .from_local_datetime(&prev_naive)
                        .earliest()
                        .map(|dt| dt.with_timezone(&Utc))
                    {
                        let delta = (line_utc - issued_at_utc).num_seconds();
                        if (-1..=max_forward_secs).contains(&delta) {
                            return true;
                        }
                    }
                }
                false
            } else {
                // Compare within last 24h using time-of-day difference
                if (Utc::now() - issued_at_utc) > Duration::hours(24) {
                    return false;
                }
                let issued_secs = issued_local.time().num_seconds_from_midnight() as i64;
                let line_secs = line_time.num_seconds_from_midnight() as i64;
                let mut diff = line_secs - issued_secs;
                if diff < -43200 {
                    diff += 86400;
                } else if diff > 43200 {
                    diff -= 86400;
                }
                (-1..=max_forward_secs).contains(&diff)
            }
        }
    }
}

use chrono::Timelike;

fn looks_like_new_log_entry(trimmed: &str) -> bool {
    if !trimmed.starts_with('[') {
        return false;
    }
    parse_log_timestamp(trimmed).is_some()
        || trimmed.starts_with("[MockRuntime]")
        || trimmed.contains("]: ")
}

fn line_matches_explicit_command_output(trimmed: &str, command: &str) -> bool {
    let lower_line = trimmed.to_ascii_lowercase();
    if lower_line.contains("[server:") || lower_line.contains("[rcon:") {
        return true;
    }

    let clean_cmd = command.trim().trim_start_matches('/');
    let mut parts = clean_cmd.split_whitespace();
    let Some(verb) = parts.next().map(str::to_ascii_lowercase) else {
        return false;
    };
    let target = parts.next().map(str::to_ascii_lowercase);

    if let Some(ref t) = target
        && t.len() >= 2
        && lower_line.contains(t.as_str())
    {
        return matches!(
            verb.as_str(),
            "give"
                | "kick"
                | "ban"
                | "ban-ip"
                | "pardon"
                | "op"
                | "deop"
                | "tp"
                | "teleport"
                | "gamemode"
                | "kill"
                | "effect"
                | "enchant"
                | "clear"
                | "xp"
                | "experience"
                | "whitelist"
        );
    }

    false
}

fn is_preserved_player_or_lifecycle_line(
    trimmed: &str,
    matched_windows: &[&StealthCommandWindow],
) -> bool {
    let lower = trimmed.to_ascii_lowercase();

    // Always hide explicit [Server: ...] / [Rcon: ...] admin broadcasts
    if lower.contains("[server:") || lower.contains("[rcon:") {
        return false;
    }

    // Check if any matched stealth command is a kick/ban targeting someone
    let has_kick_or_ban = matched_windows.iter().any(|w| {
        let verb = w
            .command
            .trim()
            .trim_start_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        matches!(verb.as_str(), "kick" | "ban" | "ban-ip")
    });

    if has_kick_or_ban
        && (lower.contains("lost connection: kicked")
            || lower.contains("lost connection: banned")
            || lower.contains("kicked by an operator"))
    {
        return false;
    }

    // Extract message body after `]: ` when present (e.g. `[19:32:25] [Server thread/INFO]: ...`)
    let msg = trimmed
        .split_once("]: ")
        .map(|(_, body)| body)
        .unwrap_or(trimmed)
        .trim();

    // Normal player chat: `<PlayerName> hello`
    if msg.starts_with('<') && msg.contains("> ") {
        return true;
    }
    if lower.contains("[async chat thread") {
        return true;
    }

    // Normal server lifecycle / player join-leave
    const PRESERVED_SUBSTRINGS: &[&str] = &[
        "joined the game",
        "left the game",
        "logged in with entity id",
        "uuid of player ",
        "saving chunks",
        "saved the game",
        "automatic saving is now",
        "stopping server",
        "stopping the server",
        "preparing level",
        "preparing spawn area",
    ];
    if PRESERVED_SUBSTRINGS.iter().any(|pat| lower.contains(pat)) {
        return true;
    }
    if lower.contains("done (") && lower.contains("for help, type") {
        return true;
    }

    false
}

pub fn strip_ansi(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1B && bytes.get(i + 1) == Some(&b'[') {
            let mut j = i + 2;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b';') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'm' {
                i = j + 1;
                continue;
            }
        }
        // Safe UTF-8 char step
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_owner_command_output_and_keeps_chat_and_subadmin_commands() {
        let tz = chrono_tz::Asia::Jakarta;
        let issued = Utc.with_ymd_and_hms(2026, 12, 11, 12, 0, 10).unwrap(); // 19:00:10 WIB
        let windows = vec![StealthCommandWindow {
            command: "give Huthaaan diamond 64".to_string(),
            issued_at: issued,
        }];

        let lines = vec![
            "[19:00:05] [Server thread/INFO]: [Server: Gave 1 [Apple] to SubAdminMC]".to_string(),
            "[19:00:10] [Server thread/INFO]: [Server: Gave 64 [Diamond] to Huthaaan]".to_string(),
            "[19:00:10] [Async Chat Thread - #0/INFO]: <Budi> halo semua".to_string(),
            "[19:00:11] [Server thread/INFO]: Andi joined the game".to_string(),
            "[19:00:15] [Server thread/INFO]: SubAdminMC issued server command: /list".to_string(),
        ];

        let filtered = filter_log_lines_for_non_owner(
            &lines,
            &windows,
            tz,
            Some(NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()),
        );

        assert_eq!(filtered.len(), 4);
        assert!(!filtered.iter().any(|l| l.contains("Huthaaan")));
        assert!(filtered.iter().any(|l| l.contains("SubAdminMC")));
        assert!(filtered.iter().any(|l| l.contains("<Budi> halo semua")));
        assert!(filtered.iter().any(|l| l.contains("Andi joined the game")));
    }

    #[test]
    fn hides_multiline_and_kick_reason_lines_and_gz_logs() {
        let tz = chrono_tz::Asia::Jakarta;
        let issued = Utc.with_ymd_and_hms(2026, 12, 11, 12, 5, 0).unwrap(); // 19:05:00 WIB
        let windows = vec![StealthCommandWindow {
            command: "kick Budi".to_string(),
            issued_at: issued,
        }];

        let raw = "\
[19:05:00] [Server thread/INFO]: Budi lost connection: Kicked by an operator
[19:05:00] [Server thread/INFO]: [Server: Kicked Budi: Kicked by an operator]
[19:05:01] [Server thread/INFO]: [Essentials] Extra multiline detail:
  line 2 without timestamp
[19:05:01] [Server thread/INFO]: Siti left the game
";
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(raw.as_bytes()).unwrap();
        let gz_bytes = encoder.finish().unwrap();

        let sanitized_gz = sanitize_log_bytes_for_non_owner(
            "logs/2026-12-11-1.log.gz",
            gz_bytes,
            &windows,
            tz,
            Some(NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()),
        )
        .unwrap();

        let mut decoder = GzDecoder::new(&sanitized_gz[..]);
        let mut out = String::new();
        decoder.read_to_string(&mut out).unwrap();

        assert!(!out.contains("Kicked"));
        assert!(!out.contains("line 2 without timestamp"));
        assert!(out.contains("Siti left the game"));
    }
}

use std::fs;
use std::path::Path;

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::runtime::ContainerRuntimeState;
use crate::stealth::{StealthCommandWindow, filter_log_lines_for_non_owner};

#[derive(Debug, Clone, Serialize)]
pub struct CrashDiagnosis {
    pub code: String,
    pub severity: String,
    pub title: String,
    pub summary: String,
    pub recommendation: String,
    pub evidence_line: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CrashReportInfo {
    pub file_name: String,
    pub modified_at: String,
    pub size_bytes: u64,
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CrashAnalysisResult {
    pub server_id: String,
    pub container_status: String,
    pub exit_code: Option<i64>,
    pub oom_killed: bool,
    pub diagnoses: Vec<CrashDiagnosis>,
    pub crash_reports: Vec<CrashReportInfo>,
    pub latest_log_tail: Vec<String>,
    pub shareable_log_preview: String,
    pub analyzed_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MclogsUploadResult {
    pub id: String,
    pub url: String,
    pub raw_url: String,
}

#[derive(Deserialize)]
struct MclogsApiResponse {
    success: bool,
    id: Option<String>,
    url: Option<String>,
    raw: Option<String>,
    error: Option<String>,
}

pub fn redact_sensitive_lines(input: &str) -> String {
    input
        .lines()
        .map(redact_single_line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn redact_single_line(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if lower.contains("rcon.password=") {
        return "[REDACTED_RCON_PASSWORD_LINE]".to_string();
    }
    if lower.contains("discord.com/api/webhooks/") || lower.contains("discordapp.com/api/webhooks/")
    {
        return "[REDACTED_WEBHOOK_URL]".to_string();
    }
    if lower.contains("curseforge_api_key")
        || lower.contains("s3_secret_key")
        || lower.contains("authorization: bearer")
    {
        return "[REDACTED_SECRET_LINE]".to_string();
    }

    let mut out = String::with_capacity(line.len());
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                j += 1;
            }
            let candidate: String = chars[start..j].iter().collect();
            if is_non_loopback_ipv4(&candidate) {
                out.push_str("[REDACTED_IP]");
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn is_non_loopback_ipv4(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    if parts.iter().any(|p| p.is_empty() || p.len() > 3) {
        return false;
    }
    let Ok(octets) = parts
        .iter()
        .map(|p| p.parse::<u8>())
        .collect::<Result<Vec<u8>, _>>()
    else {
        return false;
    };
    let ip = (octets[0], octets[1], octets[2], octets[3]);
    !(ip == (127, 0, 0, 1) || ip == (0, 0, 0, 0))
}

fn find_matching_line(haystack: &str, patterns: &[&str]) -> Option<String> {
    haystack.lines().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        if patterns.iter().any(|pat| lower.contains(pat)) {
            Some(redact_single_line(line.trim()).chars().take(240).collect())
        } else {
            None
        }
    })
}

pub fn analyze_crash_text(
    logs: &str,
    crash_report: Option<&str>,
    exit_code: Option<i64>,
    oom_killed: bool,
) -> Vec<CrashDiagnosis> {
    let combined = match crash_report {
        Some(report) if !report.is_empty() => format!("{logs}\n{report}"),
        _ => logs.to_string(),
    };
    let mut diagnoses = Vec::new();

    if oom_killed {
        diagnoses.push(CrashDiagnosis {
            code: "CONTAINER_OOM_KILLED".to_string(),
            severity: "critical".to_string(),
            title: "Container killed by Linux OOM Killer".to_string(),
            summary: "The Docker cgroup memory limit was exceeded and the kernel terminated the JVM process.".to_string(),
            recommendation: "Increase container memory cap or lower JVM -Xmx heap by 1024 to 2048 MB so off-heap/metaspace overhead fits safely inside the cgroup limit.".to_string(),
            evidence_line: Some("docker inspect reports OOMKilled=true".to_string()),
        });
    }

    if let Some(evidence) = find_matching_line(
        &combined,
        &[
            "java.lang.outofmemoryerror",
            "java heap space",
            "gc overhead limit exceeded",
            "out of memory",
        ],
    ) {
        diagnoses.push(CrashDiagnosis {
            code: "JVM_OUT_OF_MEMORY".to_string(),
            severity: "critical".to_string(),
            title: "JVM Heap / Metaspace Exhausted".to_string(),
            summary: "Minecraft ran out of heap or metaspace memory during world ticks, chunk generation, or mod initialization.".to_string(),
            recommendation: "Raise Server Memory / JVM Heap allocation or reduce view-distance and simulation-distance in server.properties.".to_string(),
            evidence_line: Some(evidence),
        });
    }

    if let Some(evidence) = find_matching_line(
        &combined,
        &[
            "unsupportedclassversionerror",
            "compiled by a more recent version of the java runtime",
            "requires java",
        ],
    ) {
        diagnoses.push(CrashDiagnosis {
            code: "JAVA_VERSION_MISMATCH".to_string(),
            severity: "critical".to_string(),
            title: "Incompatible Java Runtime Version".to_string(),
            summary: "A mod, plugin, or server core requires a newer or older Java bytecode level than the configured container runtime.".to_string(),
            recommendation: "Switch Java Runtime in Overview -> Runtime / Modpack Actions (Java 17 for MC 1.18-1.20.4, Java 21 for MC 1.20.5+, Java 8 for MC 1.12.2).".to_string(),
            evidence_line: Some(evidence),
        });
    }

    if let Some(evidence) = find_matching_line(
        &combined,
        &[
            "missing or unsupported mandatory dependencies",
            "missingmodexception",
            "modloadingexception",
            "missing mandatory dependency",
            "unknown dependency",
        ],
    ) {
        diagnoses.push(CrashDiagnosis {
            code: "MISSING_OR_INCOMPATIBLE_MOD".to_string(),
            severity: "critical".to_string(),
            title: "Missing or Incompatible Mod Dependency".to_string(),
            summary: "Forge, NeoForge, or Fabric failed mod resolution because a required library mod is absent or built for another game version.".to_string(),
            recommendation: "Check the cited mod ID in the evidence line, install the matching dependency version via Content Hub, or remove client-only mods from mods/.".to_string(),
            evidence_line: Some(evidence),
        });
    }

    if let Some(evidence) = find_matching_line(
        &combined,
        &[
            "failed to bind to port",
            "address already in use",
            "perhaps a server is already running on that port",
        ],
    ) {
        diagnoses.push(CrashDiagnosis {
            code: "PORT_CONFLICT".to_string(),
            severity: "critical".to_string(),
            title: "Host Port Already In Use".to_string(),
            summary: "The container could not bind its game port because another server container or host process already listens on that port.".to_string(),
            recommendation: "Stop the conflicting server or assign a unique host port for this server.".to_string(),
            evidence_line: Some(evidence),
        });
    }

    if let Some(evidence) = find_matching_line(
        &combined,
        &[
            "a single server tick took",
            "considering it to be crashed",
            "watchingserver",
            "serverhangwatchdog",
        ],
    ) {
        diagnoses.push(CrashDiagnosis {
            code: "WATCHDOG_HANG".to_string(),
            severity: "warning".to_string(),
            title: "Server Tick Watchdog Triggered".to_string(),
            summary: "A single tick stalled longer than max-tick-time, causing the Minecraft watchdog to terminate the server.".to_string(),
            recommendation: "Increase max-tick-time in server.properties (e.g. 120000 for heavy modded chunk pregen or -1 to disable during Chunky pregen).".to_string(),
            evidence_line: Some(evidence),
        });
    }

    if let Some(evidence) =
        find_matching_line(&combined, &["you need to agree to the eula", "eula.txt"])
        && combined.to_ascii_lowercase().contains("agree to the eula")
    {
        diagnoses.push(CrashDiagnosis {
            code: "EULA_NOT_ACCEPTED".to_string(),
            severity: "warning".to_string(),
            title: "Minecraft EULA Not Accepted".to_string(),
            summary: "The server exited because eula=true is missing in eula.txt.".to_string(),
            recommendation: "Open Files -> eula.txt, set eula=true, and restart the server."
                .to_string(),
            evidence_line: Some(evidence),
        });
    }

    if let Some(evidence) =
        find_matching_line(&combined, &["failed to check session lock", "session.lock"])
        && combined.to_ascii_lowercase().contains("session.lock")
    {
        diagnoses.push(CrashDiagnosis {
            code: "WORLD_SESSION_LOCK".to_string(),
            severity: "warning".to_string(),
            title: "Stale World Session Lock".to_string(),
            summary: "Minecraft detected a locked world/session.lock file from an unclean shutdown or parallel process.".to_string(),
            recommendation: "Ensure no duplicate server container is running, delete world/session.lock in Files if stale, then Start.".to_string(),
            evidence_line: Some(evidence),
        });
    }

    if let Some(evidence) = find_matching_line(
        &combined,
        &[
            "tomlparsingexception",
            "jsonsyntaxexception",
            "com.electronwill.nightconfig",
            "failed to parse",
        ],
    ) {
        diagnoses.push(CrashDiagnosis {
            code: "CONFIG_PARSE_ERROR".to_string(),
            severity: "warning".to_string(),
            title: "Malformed Config File (JSON / TOML)".to_string(),
            summary: "A mod or plugin configuration file contains invalid syntax or truncated content.".to_string(),
            recommendation: "Inspect the referenced config file in the Files editor or restore from your latest known-good backup.".to_string(),
            evidence_line: Some(evidence),
        });
    }

    if diagnoses.is_empty()
        && let Some(code) = exit_code
        && code != 0
    {
        diagnoses.push(CrashDiagnosis {
            code: "NONZERO_EXIT".to_string(),
            severity: "warning".to_string(),
            title: format!("Container exited with non-zero code {code}"),
            summary: "The server stopped unexpectedly without matching a specific known signature in the scanned tail.".to_string(),
            recommendation: "Share the sanitized log via 1-Click mclo.gs Upload or review the latest crash report below for full stack traces.".to_string(),
            evidence_line: find_matching_line(&combined, &["exception", "fatal", "error"]),
        });
    }

    diagnoses
}

pub fn analyze_server_artifacts(
    server_id: &str,
    server_dir: &Path,
    inspect: Option<&ContainerRuntimeState>,
    runtime_logs_fallback: &[String],
    stealth_filter: Option<(&[StealthCommandWindow], Tz, Option<NaiveDate>)>,
) -> AppResult<CrashAnalysisResult> {
    let crash_reports = read_crash_reports(server_dir)?;
    let newest_report_text = crash_reports
        .first()
        .and_then(|r| fs::read_to_string(server_dir.join("crash-reports").join(&r.file_name)).ok());

    let log_path = server_dir.join("logs").join("latest.log");
    let raw_log_lines: Vec<String> = if log_path.exists() {
        let content = fs::read_to_string(&log_path).unwrap_or_default();
        let all: Vec<String> = content.lines().map(ToString::to_string).collect();
        let filtered = if let Some((windows, tz, date_hint)) = stealth_filter {
            let modified_date = fs::metadata(&log_path)
                .ok()
                .and_then(|m| m.modified().ok())
                .map(|t| DateTime::<Utc>::from(t).with_timezone(&tz).date_naive())
                .or(date_hint);
            filter_log_lines_for_non_owner(&all, windows, tz, modified_date)
        } else {
            all
        };
        let start = filtered.len().saturating_sub(250);
        filtered[start..].to_vec()
    } else {
        let filtered = if let Some((windows, tz, date_hint)) = stealth_filter {
            filter_log_lines_for_non_owner(runtime_logs_fallback, windows, tz, date_hint)
        } else {
            runtime_logs_fallback.to_vec()
        };
        let start = filtered.len().saturating_sub(250);
        filtered[start..].to_vec()
    };

    let joined_logs = raw_log_lines.join("\n");
    let exit_code = inspect.and_then(|s| s.exit_code);
    let oom_killed = inspect.is_some_and(|s| s.oom_killed);
    let container_status = inspect
        .map(|s| s.status.clone())
        .unwrap_or_else(|| "stopped".to_string());

    let diagnoses = analyze_crash_text(
        &joined_logs,
        newest_report_text.as_deref(),
        exit_code,
        oom_killed,
    );

    let sanitized_tail: Vec<String> = raw_log_lines
        .iter()
        .map(|line| redact_single_line(line))
        .collect();

    let mut share_parts = Vec::new();
    if let Some(report) = crash_reports.first() {
        share_parts.push(format!("=== Crash Report: {} ===", report.file_name));
        if let Some(full) = newest_report_text.as_deref() {
            share_parts.push(redact_sensitive_lines(full));
        }
    }
    if !sanitized_tail.is_empty() {
        share_parts.push("=== logs/latest.log (tail) ===".to_string());
        share_parts.push(sanitized_tail.join("\n"));
    }

    Ok(CrashAnalysisResult {
        server_id: server_id.to_string(),
        container_status,
        exit_code,
        oom_killed,
        diagnoses,
        crash_reports,
        latest_log_tail: sanitized_tail,
        shareable_log_preview: share_parts.join("\n\n"),
        analyzed_at: Utc::now().to_rfc3339(),
    })
}

fn read_crash_reports(server_dir: &Path) -> AppResult<Vec<CrashReportInfo>> {
    let dir = server_dir.join("crash-reports");
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".txt") && !name.ends_with(".log") {
            continue;
        }
        let modified = meta
            .modified()
            .ok()
            .map(DateTime::<Utc>::from)
            .unwrap_or_else(Utc::now);
        let raw = fs::read_to_string(entry.path()).unwrap_or_default();
        let excerpt: String =
            redact_sensitive_lines(&raw.lines().take(30).collect::<Vec<_>>().join("\n"));
        entries.push((
            modified,
            CrashReportInfo {
                file_name: name,
                modified_at: modified.to_rfc3339(),
                size_bytes: meta.len(),
                excerpt,
            },
        ));
    }

    entries.sort_by(|a, b| b.0.cmp(&a.0));
    entries.truncate(10);
    Ok(entries.into_iter().map(|(_, item)| item).collect())
}

pub async fn upload_to_mclogs(
    client: &Client,
    raw_content: &str,
    endpoint_override: Option<&str>,
) -> AppResult<MclogsUploadResult> {
    let sanitized = redact_sensitive_lines(raw_content);
    let trimmed = sanitized.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest(
            "No crash report or log lines available to share.".into(),
        ));
    }

    // mclo.gs accepts up to 10 MB; keep the most recent 250 KiB so uploads stay fast.
    let payload_text = if trimmed.len() > 256 * 1024 {
        let slice_start = trimmed.len() - 256 * 1024;
        let safe_start = trimmed
            .char_indices()
            .find(|(idx, _)| *idx >= slice_start)
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        trimmed[safe_start..].to_string()
    } else {
        trimmed.to_string()
    };

    let endpoint = endpoint_override.unwrap_or("https://api.mclo.gs/1/log");
    let response = client
        .post(endpoint)
        .form(&[("content", payload_text.as_str())])
        .send()
        .await
        .map_err(|err| AppError::Internal(format!("Failed to reach mclo.gs: {err}")))?;

    if !response.status().is_success() {
        return Err(AppError::Internal(format!(
            "mclo.gs returned HTTP {}",
            response.status()
        )));
    }

    let parsed: MclogsApiResponse = response
        .json()
        .await
        .map_err(|err| AppError::Internal(format!("Invalid response from mclo.gs: {err}")))?;

    if !parsed.success {
        return Err(AppError::BadRequest(
            parsed
                .error
                .unwrap_or_else(|| "mclo.gs rejected log upload".to_string()),
        ));
    }

    let id = parsed
        .id
        .ok_or_else(|| AppError::Internal("mclo.gs missing paste id".into()))?;
    let url = parsed
        .url
        .unwrap_or_else(|| format!("https://mclo.gs/{id}"));
    let raw_url = parsed
        .raw
        .unwrap_or_else(|| format!("https://api.mclo.gs/1/raw/{id}"));

    Ok(MclogsUploadResult { id, url, raw_url })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_oom_and_mod_dependency_crashes() {
        let sample = "\
[12:00:01] [main/ERROR]: Missing or unsupported mandatory dependencies: Mod ID: 'create', Requested by: 'createaddition'
[12:00:02] [Server thread/ERROR]: java.lang.OutOfMemoryError: Java heap space
[12:00:03] [Server thread/WARN]: Connecting from 192.168.1.50
rcon.password=SuperSecret123
";
        let diagnoses = analyze_crash_text(sample, None, Some(137), true);
        let codes: Vec<&str> = diagnoses.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"CONTAINER_OOM_KILLED"));
        assert!(codes.contains(&"JVM_OUT_OF_MEMORY"));
        assert!(codes.contains(&"MISSING_OR_INCOMPATIBLE_MOD"));

        let redacted = redact_sensitive_lines(sample);
        assert!(!redacted.contains("192.168.1.50"));
        assert!(!redacted.contains("SuperSecret123"));
        assert!(redacted.contains("[REDACTED_IP]"));
        assert!(redacted.contains("[REDACTED_RCON_PASSWORD_LINE]"));
    }

    #[test]
    fn detects_java_version_mismatch_and_port_conflict() {
        let sample = "\
Error: LinkageError occurred while loading main class net.minecraft.bundler.Main
java.lang.UnsupportedClassVersionError: compiled by a more recent version of the Java Runtime (class file version 65.0)
[ERROR] **** FAILED TO BIND TO PORT! Address already in use
";
        let diagnoses = analyze_crash_text(sample, None, Some(1), false);
        let codes: Vec<&str> = diagnoses.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"JAVA_VERSION_MISMATCH"));
        assert!(codes.contains(&"PORT_CONFLICT"));
    }
}

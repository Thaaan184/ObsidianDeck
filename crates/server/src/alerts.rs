use chrono::Utc;
use serde::Serialize;
use tracing::warn;

use crate::error::{AppError, AppResult};
use crate::settings::load_panel_settings;
use crate::state::AppState;

#[derive(Debug, Clone, Copy)]
pub enum AlertLevel {
    Info,
    Success,
    Warning,
    Critical,
}

impl AlertLevel {
    fn color(self) -> u32 {
        match self {
            AlertLevel::Info => 0x3b82f6,
            AlertLevel::Success => 0x22c55e,
            AlertLevel::Warning => 0xf59e0b,
            AlertLevel::Critical => 0xef4444,
        }
    }
}

#[derive(Serialize)]
struct DiscordField {
    name: String,
    value: String,
    inline: bool,
}

#[derive(Serialize)]
struct DiscordFooter {
    text: String,
}

#[derive(Serialize)]
struct DiscordEmbed {
    title: String,
    description: String,
    color: u32,
    fields: Vec<DiscordField>,
    timestamp: String,
    footer: DiscordFooter,
}

#[derive(Serialize)]
struct DiscordWebhookPayload {
    username: &'static str,
    embeds: Vec<DiscordEmbed>,
}

pub fn validate_discord_webhook_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest(
            "Discord webhook URL cannot be empty".into(),
        ));
    }
    let allowed = trimmed.starts_with("https://discord.com/api/webhooks/")
        || trimmed.starts_with("https://discordapp.com/api/webhooks/")
        || trimmed.starts_with("http://127.0.0.1:")
        || trimmed.starts_with("http://localhost:");
    if !allowed {
        return Err(AppError::BadRequest(
            "Webhook URL must start with https://discord.com/api/webhooks/".into(),
        ));
    }
    Ok(trimmed.to_string())
}

pub async fn send_discord_alert(
    client: &reqwest::Client,
    webhook_url: &str,
    level: AlertLevel,
    title: &str,
    description: &str,
    fields: &[(&str, String, bool)],
) -> AppResult<()> {
    let url = validate_discord_webhook_url(webhook_url)?;
    let payload = DiscordWebhookPayload {
        username: "ObsidianDeck",
        embeds: vec![DiscordEmbed {
            title: title.to_string(),
            description: description.to_string(),
            color: level.color(),
            fields: fields
                .iter()
                .map(|(name, value, inline)| DiscordField {
                    name: (*name).to_string(),
                    value: if value.is_empty() {
                        "-".to_string()
                    } else {
                        value.chars().take(1000).collect()
                    },
                    inline: *inline,
                })
                .collect(),
            timestamp: Utc::now().to_rfc3339(),
            footer: DiscordFooter {
                text: "ObsidianDeck Control Plane".to_string(),
            },
        }],
    };

    let response = client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|err| AppError::Internal(format!("Discord webhook request failed: {err}")))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(AppError::BadRequest(format!(
            "Discord webhook returned {status}: {body}"
        )));
    }
    Ok(())
}

pub fn notify_panel_event(
    state: &AppState,
    level: AlertLevel,
    title: impl Into<String>,
    description: impl Into<String>,
    fields: Vec<(&'static str, String, bool)>,
) {
    let state = state.clone();
    let title = title.into();
    let description = description.into();

    tokio::spawn(async move {
        let settings = load_panel_settings(&state.db, &state.config).await;
        let Some(webhook_url) = settings.discord_webhook_url else {
            return;
        };
        if webhook_url.trim().is_empty() {
            return;
        }
        if let Err(err) = send_discord_alert(
            state.catalog.client(),
            &webhook_url,
            level,
            &title,
            &description,
            &fields,
        )
        .await
        {
            warn!(error = %err, event_title = %title, "failed to dispatch Discord webhook alert");
        }
    });
}

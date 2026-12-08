use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::config::AppConfig;
use crate::error::{AppError, AppResult};

const PANEL_SETTINGS_KEY: &str = "panel_config";

pub fn parse_timezone(raw: &str) -> AppResult<chrono_tz::Tz> {
    let trimmed = raw.trim();
    trimmed.parse::<chrono_tz::Tz>().map_err(|_| {
        AppError::BadRequest(format!(
            "Invalid IANA timezone '{trimmed}'. Example: Asia/Jakarta, UTC, America/New_York."
        ))
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelSettings {
    pub public_panel_url: String,
    pub public_java_address: String,
    pub public_bedrock_address: String,
    pub session_idle_timeout_minutes: i64,
    pub timezone: String,
    pub curseforge_api_key: Option<String>,
    pub discord_webhook_url: Option<String>,
    pub s3_endpoint: String,
    pub s3_bucket: String,
    pub s3_region: String,
    pub s3_access_key: String,
    pub s3_secret_key: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PublicNetworkEndpoints {
    pub public_panel_url: String,
    pub public_java_address: String,
    pub public_bedrock_address: String,
    pub session_idle_timeout_minutes: i64,
    pub timezone: String,
}

impl PanelSettings {
    pub fn from_config(config: &AppConfig) -> Self {
        Self {
            public_panel_url: config.public_panel_url.clone(),
            public_java_address: config.public_java_address.clone(),
            public_bedrock_address: config.public_bedrock_address.clone(),
            session_idle_timeout_minutes: config.session_idle_timeout_minutes.clamp(5, 1440),
            timezone: config.timezone.clone(),
            curseforge_api_key: config.curseforge_api_key.clone(),
            discord_webhook_url: None,
            s3_endpoint: String::new(),
            s3_bucket: String::new(),
            s3_region: "us-east-1".to_string(),
            s3_access_key: String::new(),
            s3_secret_key: None,
        }
    }

    pub fn s3_configured(&self) -> bool {
        !self.s3_endpoint.trim().is_empty()
            && !self.s3_bucket.trim().is_empty()
            && !self.s3_access_key.trim().is_empty()
            && self
                .s3_secret_key
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
    }

    pub fn public_endpoints(&self) -> PublicNetworkEndpoints {
        PublicNetworkEndpoints {
            public_panel_url: self.public_panel_url.clone(),
            public_java_address: self.public_java_address.clone(),
            public_bedrock_address: self.public_bedrock_address.clone(),
            session_idle_timeout_minutes: self.session_idle_timeout_minutes,
            timezone: self.timezone.clone(),
        }
    }
}

#[derive(Deserialize, Default)]
struct StoredPanelSettings {
    public_panel_url: Option<String>,
    public_java_address: Option<String>,
    public_bedrock_address: Option<String>,
    session_idle_timeout_minutes: Option<i64>,
    timezone: Option<String>,
    curseforge_api_key: Option<String>,
    discord_webhook_url: Option<String>,
    s3_endpoint: Option<String>,
    s3_bucket: Option<String>,
    s3_region: Option<String>,
    s3_access_key: Option<String>,
    s3_secret_key: Option<String>,
}

pub async fn load_panel_settings(pool: &SqlitePool, config: &AppConfig) -> PanelSettings {
    let mut base = PanelSettings::from_config(config);

    let row: Option<(String,)> = sqlx::query_as("SELECT value_json FROM settings WHERE key = ?")
        .bind(PANEL_SETTINGS_KEY)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();

    let Some((raw_json,)) = row else {
        return base;
    };

    let Ok(stored) = serde_json::from_str::<StoredPanelSettings>(&raw_json) else {
        return base;
    };

    if let Some(v) = stored.public_panel_url {
        base.public_panel_url = v;
    }
    if let Some(v) = stored.public_java_address {
        base.public_java_address = v;
    }
    if let Some(v) = stored.public_bedrock_address {
        base.public_bedrock_address = v;
    }
    if let Some(mins) = stored.session_idle_timeout_minutes {
        base.session_idle_timeout_minutes = mins.clamp(5, 1440);
    }
    if let Some(tz_raw) = stored.timezone
        && let Ok(tz) = tz_raw.trim().parse::<chrono_tz::Tz>()
    {
        base.timezone = tz.name().to_string();
    }
    if stored.curseforge_api_key.is_some() {
        base.curseforge_api_key = stored
            .curseforge_api_key
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty());
    }
    if stored.discord_webhook_url.is_some() {
        base.discord_webhook_url = stored
            .discord_webhook_url
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty());
    }
    if let Some(v) = stored.s3_endpoint {
        base.s3_endpoint = v;
    }
    if let Some(v) = stored.s3_bucket {
        base.s3_bucket = v;
    }
    if let Some(v) = stored.s3_region {
        let trimmed = v.trim().to_string();
        if !trimmed.is_empty() {
            base.s3_region = trimmed;
        }
    }
    if let Some(v) = stored.s3_access_key {
        base.s3_access_key = v;
    }
    if stored.s3_secret_key.is_some() {
        base.s3_secret_key = stored
            .s3_secret_key
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty());
    }

    base
}

pub async fn save_panel_settings(pool: &SqlitePool, settings: &PanelSettings) -> AppResult<()> {
    let normalized = PanelSettings {
        public_panel_url: settings.public_panel_url.trim().to_string(),
        public_java_address: settings.public_java_address.trim().to_string(),
        public_bedrock_address: settings.public_bedrock_address.trim().to_string(),
        session_idle_timeout_minutes: settings.session_idle_timeout_minutes.clamp(5, 1440),
        timezone: settings
            .timezone
            .trim()
            .parse::<chrono_tz::Tz>()
            .map(|tz| tz.name().to_string())
            .unwrap_or_else(|_| "Asia/Jakarta".to_string()),
        curseforge_api_key: settings
            .curseforge_api_key
            .as_ref()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty()),
        discord_webhook_url: settings
            .discord_webhook_url
            .as_ref()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty()),
        s3_endpoint: settings.s3_endpoint.trim().trim_end_matches('/').to_string(),
        s3_bucket: settings.s3_bucket.trim().to_string(),
        s3_region: {
            let trimmed = settings.s3_region.trim();
            if trimmed.is_empty() {
                "us-east-1".to_string()
            } else {
                trimmed.to_string()
            }
        },
        s3_access_key: settings.s3_access_key.trim().to_string(),
        s3_secret_key: settings
            .s3_secret_key
            .as_ref()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty()),
    };

    let json = serde_json::to_string(&normalized)
        .map_err(|e| AppError::Internal(format!("settings serialize error: {e}")))?;
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO settings (key, value_json, updated_at)
         VALUES (?, ?, ?)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
    )
    .bind(PANEL_SETTINGS_KEY)
    .bind(json)
    .bind(now)
    .execute(pool)
    .await?;

    Ok(())
}

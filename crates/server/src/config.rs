use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub bind_addr: SocketAddr,
    pub data_dir: PathBuf,
    pub host_data_dir: PathBuf,
    pub docker_socket: Option<String>,
    pub cookie_secure: bool,
    pub allow_mock_runtime: bool,
    pub public_panel_url: String,
    pub public_java_address: String,
    pub public_bedrock_address: String,
    pub session_idle_timeout_minutes: i64,
    pub timezone: String,
    pub curseforge_api_key: Option<String>,
}

impl AppConfig {
    pub fn from_env() -> Result<Self, String> {
        let bind_raw = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
        let bind_addr: SocketAddr = bind_raw
            .parse()
            .map_err(|err| format!("invalid BIND_ADDR '{bind_raw}': {err}"))?;

        let data_dir = PathBuf::from(
            std::env::var("DATA_DIR").unwrap_or_else(|_| "./data".to_string()),
        );
        let host_data_dir = std::env::var("HOST_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| data_dir.clone());

        let docker_socket = trim_non_empty_env("DOCKER_SOCKET");
        let cookie_secure = parse_bool_env("COOKIE_SECURE", false);
        let allow_mock_runtime = parse_bool_env("ALLOW_MOCK_RUNTIME", false);
        let public_panel_url = trim_non_empty_env("PUBLIC_PANEL_URL").unwrap_or_default();
        let public_java_address = trim_non_empty_env("PUBLIC_JAVA_ADDRESS").unwrap_or_default();
        let public_bedrock_address = trim_non_empty_env("PUBLIC_BEDROCK_ADDRESS").unwrap_or_default();
        let session_idle_timeout_minutes = std::env::var("SESSION_IDLE_TIMEOUT_MINUTES")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(30)
            .clamp(5, 1440);
        let timezone = trim_non_empty_env("TZ")
            .and_then(|raw| raw.parse::<chrono_tz::Tz>().ok().map(|tz| tz.name().to_string()))
            .unwrap_or_else(|| "Asia/Jakarta".to_string());
        let curseforge_api_key = trim_non_empty_env("CURSEFORGE_API_KEY");

        Ok(Self {
            bind_addr,
            data_dir,
            host_data_dir,
            docker_socket,
            cookie_secure,
            allow_mock_runtime,
            public_panel_url,
            public_java_address,
            public_bedrock_address,
            session_idle_timeout_minutes,
            timezone,
            curseforge_api_key,
        })
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("obsidiandeck.db")
    }

    pub fn for_mock_dir(dir: PathBuf) -> Self {
        Self {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            host_data_dir: dir.clone(),
            data_dir: dir,
            docker_socket: None,
            cookie_secure: false,
            allow_mock_runtime: true,
            public_panel_url: String::new(),
            public_java_address: String::new(),
            public_bedrock_address: String::new(),
            session_idle_timeout_minutes: 30,
            timezone: "Asia/Jakarta".to_string(),
            curseforge_api_key: None,
        }
    }
}

fn trim_non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn parse_bool_env(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(val) => matches!(val.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        Err(_) => default,
    }
}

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

        let docker_socket = std::env::var("DOCKER_SOCKET")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        let cookie_secure = parse_bool_env("COOKIE_SECURE", false);
        let allow_mock_runtime = parse_bool_env("ALLOW_MOCK_RUNTIME", false);

        Ok(Self {
            bind_addr,
            data_dir,
            host_data_dir,
            docker_socket,
            cookie_secure,
            allow_mock_runtime,
        })
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("obsidiandeck.db")
    }
}

fn parse_bool_env(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(val) => matches!(val.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        Err(_) => default,
    }
}

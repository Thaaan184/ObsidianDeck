use async_trait::async_trait;
use serde::Serialize;
use tokio::sync::mpsc;

use crate::error::AppResult;

#[derive(Debug, Clone, Serialize)]
pub struct DockerHealthInfo {
    pub connected: bool,
    pub mode: String,
    pub version: Option<String>,
    pub api_version: Option<String>,
    pub os: Option<String>,
    pub architecture: Option<String>,
    pub containers_running: i64,
    pub containers_total: i64,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManagedContainerSummary {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct ServerContainerSpec {
    pub server_id: String,
    pub container_name: String,
    pub image: String,
    pub host_data_dir: String,
    pub host_port: u16,
    pub bedrock_port: Option<u16>,
    pub container_memory_mb: i64,
    pub cmd: Vec<String>,
    pub timezone: String,
}

#[derive(Debug, Clone)]
pub struct SleepProxyContainerSpec {
    pub server_id: String,
    pub container_name: String,
    pub host_data_dir: String,
    pub host_port: u16,
    pub timezone: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ContainerRuntimeState {
    pub exists: bool,
    pub running: bool,
    pub status: String,
    pub exit_code: Option<i64>,
    pub oom_killed: bool,
    pub started_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ContainerStatsSnapshot {
    pub cpu_percent: f64,
    pub memory_usage_bytes: u64,
    pub memory_limit_bytes: u64,
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
}

#[async_trait]
pub trait ContainerRuntime: Send + Sync {
    async fn docker_info(&self) -> DockerHealthInfo;
    async fn list_managed_containers(&self) -> Vec<ManagedContainerSummary>;
    async fn ensure_image(&self, image: &str) -> AppResult<()>;
    async fn create_and_start_server(&self, spec: &ServerContainerSpec) -> AppResult<String>;
    async fn create_and_start_sleep_proxy(&self, spec: &SleepProxyContainerSpec) -> AppResult<String>;
    async fn stop_server(&self, container_id: &str) -> AppResult<()>;
    async fn kill_server(&self, container_id: &str) -> AppResult<()>;
    async fn remove_container(&self, container_id: &str) -> AppResult<()>;
    async fn inspect_server(&self, container_id: &str) -> AppResult<ContainerRuntimeState>;
    async fn send_command(&self, container_id: &str, command: &str) -> AppResult<()>;
    async fn fetch_recent_logs(&self, container_id: &str, tail: usize) -> AppResult<Vec<String>>;
    async fn subscribe_logs(
        &self,
        container_id: &str,
        tail: usize,
        timezone: &str,
    ) -> AppResult<mpsc::Receiver<String>>;
    async fn stats_snapshot(&self, container_id: &str) -> AppResult<ContainerStatsSnapshot>;
}

pub mod docker;
pub mod mock;

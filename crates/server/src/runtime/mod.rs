use async_trait::async_trait;
use serde::Serialize;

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

#[async_trait]
pub trait ContainerRuntime: Send + Sync {
    async fn docker_info(&self) -> DockerHealthInfo;
    async fn list_managed_containers(&self) -> Vec<ManagedContainerSummary>;
}

pub mod docker;
pub mod mock;

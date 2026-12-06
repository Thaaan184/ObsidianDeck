use async_trait::async_trait;

use crate::runtime::{ContainerRuntime, DockerHealthInfo, ManagedContainerSummary};

#[derive(Default)]
pub struct MockRuntime;

#[async_trait]
impl ContainerRuntime for MockRuntime {
    async fn docker_info(&self) -> DockerHealthInfo {
        DockerHealthInfo {
            connected: true,
            mode: "mock".to_string(),
            version: Some("mock-runtime".to_string()),
            api_version: Some("1.47".to_string()),
            os: Some(std::env::consts::OS.to_string()),
            architecture: Some(std::env::consts::ARCH.to_string()),
            containers_running: 0,
            containers_total: 0,
            error_message: None,
        }
    }

    async fn list_managed_containers(&self) -> Vec<ManagedContainerSummary> {
        Vec::new()
    }
}

use async_trait::async_trait;
use bollard::container::ListContainersOptions;
use bollard::Docker;
use std::collections::HashMap;
use tracing::warn;

use crate::runtime::{ContainerRuntime, DockerHealthInfo, ManagedContainerSummary};

pub struct DockerRuntime {
    client: Result<Docker, String>,
}

impl DockerRuntime {
    pub fn connect(socket_override: Option<&str>) -> Self {
        let client = match socket_override {
            #[cfg(unix)]
            Some(path) if path.starts_with("unix://") || path.starts_with('/') => {
                Docker::connect_with_unix(path, 10, bollard::API_DEFAULT_VERSION)
                    .map_err(|err| err.to_string())
            }
            Some(addr) if addr.starts_with("tcp://") || addr.starts_with("http://") => {
                Docker::connect_with_http(addr, 10, bollard::API_DEFAULT_VERSION)
                    .map_err(|err| err.to_string())
            }
            _ => Docker::connect_with_local_defaults().map_err(|err| err.to_string()),
        };

        if let Err(ref err) = client {
            warn!(error = %err, "docker client initialization deferred or unavailable");
        }

        Self { client }
    }
}

#[async_trait]
impl ContainerRuntime for DockerRuntime {
    async fn docker_info(&self) -> DockerHealthInfo {
        let docker = match &self.client {
            Ok(client) => client,
            Err(err) => {
                return DockerHealthInfo {
                    connected: false,
                    mode: "docker".to_string(),
                    version: None,
                    api_version: None,
                    os: None,
                    architecture: None,
                    containers_running: 0,
                    containers_total: 0,
                    error_message: Some(err.clone()),
                };
            }
        };

        let version_res = docker.version().await;
        let info_res = docker.info().await;

        match (version_res, info_res) {
            (Ok(ver), Ok(info)) => DockerHealthInfo {
                connected: true,
                mode: "docker".to_string(),
                version: ver.version,
                api_version: ver.api_version,
                os: info.operating_system,
                architecture: info.architecture,
                containers_running: info.containers_running.unwrap_or(0),
                containers_total: info.containers.unwrap_or(0),
                error_message: None,
            },
            (Err(err), _) | (_, Err(err)) => DockerHealthInfo {
                connected: false,
                mode: "docker".to_string(),
                version: None,
                api_version: None,
                os: None,
                architecture: None,
                containers_running: 0,
                containers_total: 0,
                error_message: Some(err.to_string()),
            },
        }
    }

    async fn list_managed_containers(&self) -> Vec<ManagedContainerSummary> {
        let Ok(docker) = &self.client else {
            return Vec::new();
        };

        let mut filters = HashMap::new();
        filters.insert("label", vec!["obsidiandeck.managed=true"]);

        let options = ListContainersOptions {
            all: true,
            filters,
            ..Default::default()
        };

        match docker.list_containers(Some(options)).await {
            Ok(list) => list
                .into_iter()
                .map(|c| ManagedContainerSummary {
                    id: c.id.unwrap_or_default(),
                    name: c
                        .names
                        .and_then(|mut n| n.drain(..).next())
                        .unwrap_or_default()
                        .trim_start_matches('/')
                        .to_string(),
                    image: c.image.unwrap_or_default(),
                    state: c.state.unwrap_or_default(),
                    status: c.status.unwrap_or_default(),
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}

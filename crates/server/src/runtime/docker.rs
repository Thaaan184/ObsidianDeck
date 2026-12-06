use async_trait::async_trait;
use bollard::container::{
    AttachContainerOptions, Config, CreateContainerOptions, KillContainerOptions,
    ListContainersOptions, LogOutput, LogsOptions, RemoveContainerOptions, StartContainerOptions,
    StatsOptions, StopContainerOptions,
};
use bollard::image::CreateImageOptions;
use bollard::models::{HostConfig, PortBinding};
use bollard::Docker;
use futures_util::StreamExt;
use std::collections::HashMap;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tracing::warn;

use crate::error::{AppError, AppResult};
use crate::runtime::{
    ContainerRuntime, ContainerRuntimeState, ContainerStatsSnapshot, DockerHealthInfo,
    ManagedContainerSummary, ServerContainerSpec,
};

pub struct DockerRuntime {
    client: Result<Docker, String>,
}

impl DockerRuntime {
    pub fn connect(socket_override: Option<&str>) -> Self {
        let client = match socket_override {
            #[cfg(unix)]
            Some(path) if path.starts_with("unix://") || path.starts_with('/') => {
                Docker::connect_with_unix(path, 15, bollard::API_DEFAULT_VERSION)
                    .map_err(|err| err.to_string())
            }
            Some(addr) if addr.starts_with("tcp://") || addr.starts_with("http://") => {
                Docker::connect_with_http(addr, 15, bollard::API_DEFAULT_VERSION)
                    .map_err(|err| err.to_string())
            }
            _ => Docker::connect_with_local_defaults().map_err(|err| err.to_string()),
        };

        if let Err(ref err) = client {
            warn!(error = %err, "docker client initialization deferred or unavailable");
        }

        Self { client }
    }

    fn require_docker(&self) -> AppResult<&Docker> {
        self.client
            .as_ref()
            .map_err(|err| AppError::Internal(format!("Docker Engine is unavailable: {err}")))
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

    async fn ensure_image(&self, image: &str) -> AppResult<()> {
        let docker = self.require_docker()?;
        if docker.inspect_image(image).await.is_ok() {
            return Ok(());
        }

        let (repo, tag) = match image.rsplit_once(':') {
            Some((r, t)) if !t.contains('/') => (r, t),
            _ => (image, "latest"),
        };

        let mut stream = docker.create_image(
            Some(CreateImageOptions {
                from_image: repo,
                tag,
                ..Default::default()
            }),
            None,
            None,
        );

        while let Some(item) = stream.next().await {
            item.map_err(|e| AppError::Internal(format!("failed to pull image {image}: {e}")))?;
        }

        Ok(())
    }

    async fn create_and_start_server(&self, spec: &ServerContainerSpec) -> AppResult<String> {
        let docker = self.require_docker()?;
        self.ensure_image(&spec.image).await?;

        let mut labels = HashMap::new();
        labels.insert("obsidiandeck.managed".to_string(), "true".to_string());
        labels.insert(
            "obsidiandeck.server_id".to_string(),
            spec.server_id.clone(),
        );

        let mut exposed_ports = HashMap::new();
        exposed_ports.insert("25565/tcp".to_string(), HashMap::new());

        let mut port_bindings = HashMap::new();
        port_bindings.insert(
            "25565/tcp".to_string(),
            Some(vec![PortBinding {
                host_ip: Some("0.0.0.0".to_string()),
                host_port: Some(spec.host_port.to_string()),
            }]),
        );

        if let Some(bedrock_port) = spec.bedrock_port {
            exposed_ports.insert("19132/udp".to_string(), HashMap::new());
            port_bindings.insert(
                "19132/udp".to_string(),
                Some(vec![PortBinding {
                    host_ip: Some("0.0.0.0".to_string()),
                    host_port: Some(bedrock_port.to_string()),
                }]),
            );
        }

        let puid = std::env::var("PUID")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "1000".to_string());
        let pgid = std::env::var("PGID")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "1000".to_string());
        let container_user = format!("{}:{}", puid.trim(), pgid.trim());

        let host_config = HostConfig {
            binds: Some(vec![format!("{}:/data", spec.host_data_dir)]),
            memory: Some(spec.container_memory_mb * 1024 * 1024),
            port_bindings: Some(port_bindings),
            ..Default::default()
        };

        let config = Config {
            image: Some(spec.image.clone()),
            cmd: Some(spec.cmd.clone()),
            user: Some(container_user),
            env: Some(vec!["HOME=/data".to_string()]),
            working_dir: Some("/data".to_string()),
            open_stdin: Some(true),
            stdin_once: Some(false),
            attach_stdin: Some(true),
            attach_stdout: Some(true),
            attach_stderr: Some(true),
            tty: Some(false),
            labels: Some(labels),
            exposed_ports: Some(exposed_ports),
            host_config: Some(host_config),
            ..Default::default()
        };

        let created = docker
            .create_container(
                Some(CreateContainerOptions {
                    name: spec.container_name.as_str(),
                    platform: None,
                }),
                config,
            )
            .await
            .map_err(|e| AppError::Internal(format!("docker create failed: {e}")))?;

        docker
            .start_container(&created.id, None::<StartContainerOptions<String>>)
            .await
            .map_err(|e| AppError::Internal(format!("docker start failed: {e}")))?;

        Ok(created.id)
    }

    async fn stop_server(&self, container_id: &str) -> AppResult<()> {
        let docker = self.require_docker()?;
        // Try graceful Minecraft save via stdin `stop` before falling back to SIGTERM.
        let _ = self.send_command(container_id, "stop").await;
        for _ in 0..15 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if let Ok(state) = self.inspect_server(container_id).await
                && !state.running
            {
                return Ok(());
            }
        }

        docker
            .stop_container(container_id, Some(StopContainerOptions { t: 10 }))
            .await
            .map_err(|e| AppError::Internal(format!("docker stop failed: {e}")))?;
        Ok(())
    }

    async fn kill_server(&self, container_id: &str) -> AppResult<()> {
        let docker = self.require_docker()?;
        docker
            .kill_container(
                container_id,
                Some(KillContainerOptions { signal: "SIGKILL" }),
            )
            .await
            .map_err(|e| AppError::Internal(format!("docker kill failed: {e}")))?;
        Ok(())
    }

    async fn remove_container(&self, container_id: &str) -> AppResult<()> {
        let docker = self.require_docker()?;
        let res = docker
            .remove_container(
                container_id,
                Some(RemoveContainerOptions {
                    force: true,
                    ..Default::default()
                }),
            )
            .await;

        match res {
            Ok(()) => Ok(()),
            Err(bollard::errors::Error::DockerResponseServerError { status_code: 404, .. }) => {
                Ok(())
            }
            Err(e) => Err(AppError::Internal(format!("docker remove failed: {e}"))),
        }
    }

    async fn inspect_server(&self, container_id: &str) -> AppResult<ContainerRuntimeState> {
        let docker = self.require_docker()?;
        let info = match docker.inspect_container(container_id, None).await {
            Ok(info) => info,
            Err(bollard::errors::Error::DockerResponseServerError { status_code: 404, .. }) => {
                return Ok(ContainerRuntimeState {
                    exists: false,
                    running: false,
                    status: "stopped".to_string(),
                    exit_code: None,
                    oom_killed: false,
                    started_at: None,
                });
            }
            Err(e) => return Err(AppError::Internal(format!("docker inspect failed: {e}"))),
        };

        let state = info.state.unwrap_or_default();
        let running = state.running.unwrap_or(false);
        let oom_killed = state.oom_killed.unwrap_or(false);
        let exit_code = state.exit_code;
        let status = if running {
            "online".to_string()
        } else if oom_killed || exit_code.unwrap_or(0) != 0 {
            "crashed".to_string()
        } else {
            "stopped".to_string()
        };

        Ok(ContainerRuntimeState {
            exists: true,
            running,
            status,
            exit_code,
            oom_killed,
            started_at: state.started_at,
        })
    }

    async fn send_command(&self, container_id: &str, command: &str) -> AppResult<()> {
        let docker = self.require_docker()?;
        let mut attached = docker
            .attach_container(
                container_id,
                Some(AttachContainerOptions::<String> {
                    stdin: Some(true),
                    stdout: Some(false),
                    stderr: Some(false),
                    stream: Some(true),
                    ..Default::default()
                }),
            )
            .await
            .map_err(|e| AppError::Internal(format!("docker attach failed: {e}")))?;

        let line = format!("{}\n", command.trim_end_matches(['\r', '\n']));
        attached
            .input
            .write_all(line.as_bytes())
            .await
            .map_err(|e| AppError::Internal(format!("stdin write failed: {e}")))?;
        attached
            .input
            .flush()
            .await
            .map_err(|e| AppError::Internal(format!("stdin flush failed: {e}")))?;
        Ok(())
    }

    async fn fetch_recent_logs(&self, container_id: &str, tail: usize) -> AppResult<Vec<String>> {
        let docker = self.require_docker()?;
        let mut stream = docker.logs(
            container_id,
            Some(LogsOptions {
                follow: false,
                stdout: true,
                stderr: true,
                tail: tail.to_string(),
                ..Default::default()
            }),
        );

        let mut lines = Vec::new();
        while let Some(chunk) = stream.next().await {
            if let Ok(output) = chunk {
                let text = match output {
                    LogOutput::StdOut { message }
                    | LogOutput::StdErr { message }
                    | LogOutput::Console { message }
                    | LogOutput::StdIn { message } => String::from_utf8_lossy(&message).into_owned(),
                };
                for line in text.lines() {
                    lines.push(line.to_string());
                }
            }
        }
        Ok(lines)
    }

    async fn subscribe_logs(
        &self,
        container_id: &str,
        tail: usize,
    ) -> AppResult<mpsc::Receiver<String>> {
        let docker = self.require_docker()?.clone();
        let container_id = container_id.to_string();
        let (tx, rx) = mpsc::channel(256);

        tokio::spawn(async move {
            let mut stream = docker.logs(
                &container_id,
                Some(LogsOptions {
                    follow: true,
                    stdout: true,
                    stderr: true,
                    tail: tail.to_string(),
                    ..Default::default()
                }),
            );

            while let Some(item) = stream.next().await {
                let Ok(output) = item else {
                    break;
                };
                let text = match output {
                    LogOutput::StdOut { message }
                    | LogOutput::StdErr { message }
                    | LogOutput::Console { message }
                    | LogOutput::StdIn { message } => String::from_utf8_lossy(&message).into_owned(),
                };
                for line in text.lines() {
                    if tx.send(line.to_string()).await.is_err() {
                        return;
                    }
                }
            }
        });

        Ok(rx)
    }

    async fn stats_snapshot(&self, container_id: &str) -> AppResult<ContainerStatsSnapshot> {
        let docker = self.require_docker()?;
        let mut stream = docker.stats(
            container_id,
            Some(StatsOptions {
                stream: false,
                one_shot: true,
            }),
        );

        let Some(Ok(stats)) = stream.next().await else {
            return Ok(ContainerStatsSnapshot::default());
        };

        let cpu_delta = stats
            .cpu_stats
            .cpu_usage
            .total_usage
            .saturating_sub(stats.precpu_stats.cpu_usage.total_usage) as f64;
        let system_delta = stats
            .cpu_stats
            .system_cpu_usage
            .unwrap_or(0)
            .saturating_sub(stats.precpu_stats.system_cpu_usage.unwrap_or(0))
            as f64;
        let cpus = stats.cpu_stats.online_cpus.unwrap_or(1).max(1) as f64;
        let cpu_percent = if system_delta > 0.0 && cpu_delta > 0.0 {
            (cpu_delta / system_delta) * cpus * 100.0
        } else {
            0.0
        };

        let memory_usage_bytes = stats.memory_stats.usage.unwrap_or(0);
        let memory_limit_bytes = stats.memory_stats.limit.unwrap_or(0);

        let (net_rx_bytes, net_tx_bytes) = stats
            .networks
            .map(|nets| {
                nets.values().fold((0u64, 0u64), |(rx, tx), n| {
                    (rx + n.rx_bytes, tx + n.tx_bytes)
                })
            })
            .unwrap_or((0, 0));

        Ok(ContainerStatsSnapshot {
            cpu_percent,
            memory_usage_bytes,
            memory_limit_bytes,
            net_rx_bytes,
            net_tx_bytes,
        })
    }
}

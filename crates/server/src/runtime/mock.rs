use async_trait::async_trait;
use chrono::Utc;
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::sync::{broadcast, mpsc};

use crate::error::{AppError, AppResult};
use crate::runtime::{
    ContainerRuntime, ContainerRuntimeState, ContainerStatsSnapshot, DockerHealthInfo,
    ManagedContainerSummary, ServerContainerSpec, SleepProxyContainerSpec,
};

struct MockContainer {
    spec: ServerContainerSpec,
    running: bool,
    exit_code: Option<i64>,
    started_at: Option<String>,
    logs: Vec<String>,
    log_tx: broadcast::Sender<String>,
}

#[derive(Default)]
pub struct MockRuntime {
    containers: Mutex<HashMap<String, MockContainer>>,
}

#[async_trait]
impl ContainerRuntime for MockRuntime {
    async fn docker_info(&self) -> DockerHealthInfo {
        let guard = self.containers.lock().expect("mock runtime lock");
        let running = guard.values().filter(|c| c.running).count() as i64;
        DockerHealthInfo {
            connected: true,
            mode: "mock".to_string(),
            version: Some("mock-runtime".to_string()),
            api_version: Some("1.47".to_string()),
            os: Some(std::env::consts::OS.to_string()),
            architecture: Some(std::env::consts::ARCH.to_string()),
            containers_running: running,
            containers_total: guard.len() as i64,
            error_message: None,
        }
    }

    async fn list_managed_containers(&self) -> Vec<ManagedContainerSummary> {
        let guard = self.containers.lock().expect("mock runtime lock");
        guard
            .iter()
            .map(|(id, c)| ManagedContainerSummary {
                id: id.clone(),
                name: c.spec.container_name.clone(),
                image: c.spec.image.clone(),
                state: if c.running { "running" } else { "exited" }.to_string(),
                status: if c.running { "Up" } else { "Exited" }.to_string(),
            })
            .collect()
    }

    async fn ensure_image(&self, _image: &str) -> AppResult<()> {
        Ok(())
    }

    async fn create_and_start_server(&self, spec: &ServerContainerSpec) -> AppResult<String> {
        let mut guard = self.containers.lock().expect("mock runtime lock");
        let id = format!("mock-{}", spec.server_id);
        let (log_tx, _) = broadcast::channel(128);
        let boot_line = format!(
            "[MockRuntime] Starting {} ({}) on port {}",
            spec.container_name, spec.image, spec.host_port
        );
        let ready_line = "[Server thread/INFO]: Done (0.42s)! For help, type \"help\"".to_string();
        let _ = log_tx.send(boot_line.clone());
        let _ = log_tx.send(ready_line.clone());

        guard.insert(
            id.clone(),
            MockContainer {
                spec: spec.clone(),
                running: true,
                exit_code: None,
                started_at: Some(Utc::now().to_rfc3339()),
                logs: vec![boot_line, ready_line],
                log_tx,
            },
        );
        Ok(id)
    }

    async fn create_and_start_sleep_proxy(&self, spec: &SleepProxyContainerSpec) -> AppResult<String> {
        let mut guard = self.containers.lock().expect("mock runtime lock");
        let id = format!("mock-sleep-{}", spec.server_id);
        let (log_tx, _) = broadcast::channel(16);
        guard.insert(
            id.clone(),
            MockContainer {
                spec: ServerContainerSpec {
                    server_id: spec.server_id.clone(),
                    container_name: spec.container_name.clone(),
                    image: "obsidiandeck-sleep-proxy".to_string(),
                    host_data_dir: spec.host_data_dir.clone(),
                    host_port: spec.host_port,
                    bedrock_port: None,
                    container_memory_mb: 64,
                    cmd: vec!["sleep-proxy".to_string()],
                    timezone: spec.timezone.clone(),
                },
                running: true,
                exit_code: None,
                started_at: Some(Utc::now().to_rfc3339()),
                logs: vec!["[SleepProxy] Listening".to_string()],
                log_tx,
            },
        );
        Ok(id)
    }

    async fn stop_server(&self, container_id: &str) -> AppResult<()> {
        let mut guard = self.containers.lock().expect("mock runtime lock");
        let c = guard
            .get_mut(container_id)
            .ok_or_else(|| AppError::NotFound("Container not found.".to_string()))?;
        c.running = false;
        c.exit_code = Some(0);
        let line = "[Server thread/INFO]: Stopping server".to_string();
        c.logs.push(line.clone());
        let _ = c.log_tx.send(line);
        Ok(())
    }

    async fn kill_server(&self, container_id: &str) -> AppResult<()> {
        let mut guard = self.containers.lock().expect("mock runtime lock");
        let c = guard
            .get_mut(container_id)
            .ok_or_else(|| AppError::NotFound("Container not found.".to_string()))?;
        c.running = false;
        c.exit_code = Some(137);
        let line = "[MockRuntime] Process killed (SIGKILL)".to_string();
        c.logs.push(line.clone());
        let _ = c.log_tx.send(line);
        Ok(())
    }

    async fn remove_container(&self, container_id: &str) -> AppResult<()> {
        let mut guard = self.containers.lock().expect("mock runtime lock");
        guard.remove(container_id);
        Ok(())
    }

    async fn inspect_server(&self, container_id: &str) -> AppResult<ContainerRuntimeState> {
        let guard = self.containers.lock().expect("mock runtime lock");
        let Some(c) = guard.get(container_id) else {
            return Ok(ContainerRuntimeState::default());
        };
        Ok(ContainerRuntimeState {
            exists: true,
            running: c.running,
            status: if c.running { "online" } else { "stopped" }.to_string(),
            exit_code: c.exit_code,
            oom_killed: false,
            started_at: c.started_at.clone(),
        })
    }

    async fn send_command(&self, container_id: &str, command: &str) -> AppResult<()> {
        let mut guard = self.containers.lock().expect("mock runtime lock");
        let c = guard
            .get_mut(container_id)
            .ok_or_else(|| AppError::NotFound("Container not found.".to_string()))?;
        if !c.running {
            return Err(AppError::BadRequest("Server is not running.".to_string()));
        }
        let line = format!("[Console] > {command}");
        c.logs.push(line.clone());
        let _ = c.log_tx.send(line);
        Ok(())
    }

    async fn fetch_recent_logs(&self, container_id: &str, tail: usize) -> AppResult<Vec<String>> {
        let guard = self.containers.lock().expect("mock runtime lock");
        let Some(c) = guard.get(container_id) else {
            return Ok(Vec::new());
        };
        let start = c.logs.len().saturating_sub(tail);
        Ok(c.logs[start..].to_vec())
    }

    async fn subscribe_logs(
        &self,
        container_id: &str,
        tail: usize,
        _timezone: &str,
    ) -> AppResult<mpsc::Receiver<String>> {
        let (backlog, mut rx_bcast) = {
            let guard = self.containers.lock().expect("mock runtime lock");
            let c = guard
                .get(container_id)
                .ok_or_else(|| AppError::NotFound("Container not found.".to_string()))?;
            let start = c.logs.len().saturating_sub(tail);
            (c.logs[start..].to_vec(), c.log_tx.subscribe())
        };

        let (tx, rx) = mpsc::channel(128);
        tokio::spawn(async move {
            for line in backlog {
                if tx.send(line).await.is_err() {
                    return;
                }
            }
            while let Ok(line) = rx_bcast.recv().await {
                if tx.send(line).await.is_err() {
                    break;
                }
            }
        });
        Ok(rx)
    }

    async fn stats_snapshot(&self, container_id: &str) -> AppResult<ContainerStatsSnapshot> {
        let guard = self.containers.lock().expect("mock runtime lock");
        let Some(c) = guard.get(container_id) else {
            return Ok(ContainerStatsSnapshot::default());
        };
        if !c.running {
            return Ok(ContainerStatsSnapshot::default());
        }
        Ok(ContainerStatsSnapshot {
            cpu_percent: 4.2,
            memory_usage_bytes: 512 * 1024 * 1024,
            memory_limit_bytes: (c.spec.container_memory_mb as u64) * 1024 * 1024,
            net_rx_bytes: 4096,
            net_tx_bytes: 8192,
        })
    }
}

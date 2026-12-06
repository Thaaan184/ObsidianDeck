use serde::Serialize;
use std::path::Path;
use sysinfo::{Disks, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::runtime::DockerHealthInfo;

#[derive(Debug, Clone, Serialize)]
pub struct HostTelemetry {
    pub hostname: String,
    pub os_name: String,
    pub cpu_brand: String,
    pub cpu_cores: usize,
    pub cpu_usage_percent: f32,
    pub memory_total_bytes: u64,
    pub memory_used_bytes: u64,
    pub memory_available_bytes: u64,
    pub disk_total_bytes: u64,
    pub disk_available_bytes: u64,
    pub panel_rss_bytes: u64,
    pub host_uptime_seconds: u64,
    pub docker: DockerHealthInfo,
}

pub fn collect_host_telemetry(data_dir: &Path, docker: DockerHealthInfo) -> HostTelemetry {
    let mut sys = System::new_all();
    sys.refresh_cpu_usage();
    sys.refresh_memory();

    let pid = Pid::from_u32(std::process::id());
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    let panel_rss_bytes = sys.process(pid).map_or(0, |p| p.memory());

    let cpu_cores = sys.cpus().len();
    let cpu_brand = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown CPU".to_string());
    let cpu_usage_percent = sys.global_cpu_usage();

    let disks = Disks::new_with_refreshed_list();
    let canonical_data = std::fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    let selected_disk = disks
        .iter()
        .filter(|d| canonical_data.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .or_else(|| disks.iter().next());

    let (disk_total_bytes, disk_available_bytes) = selected_disk
        .map(|d| (d.total_space(), d.available_space()))
        .unwrap_or((0, 0));

    HostTelemetry {
        hostname: System::host_name().unwrap_or_else(|| "host".to_string()),
        os_name: System::long_os_version().unwrap_or_else(|| std::env::consts::OS.to_string()),
        cpu_brand,
        cpu_cores,
        cpu_usage_percent,
        memory_total_bytes: sys.total_memory(),
        memory_used_bytes: sys.used_memory(),
        memory_available_bytes: sys.available_memory(),
        disk_total_bytes,
        disk_available_bytes,
        panel_rss_bytes,
        host_uptime_seconds: System::uptime(),
        docker,
    }
}

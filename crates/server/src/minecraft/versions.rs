use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerSoftware {
    Vanilla,
    Paper,
    Purpur,
    Folia,
    Fabric,
    Quilt,
    Neoforge,
    Forge,
    Velocity,
}

impl ServerSoftware {
    pub fn as_str(self) -> &'static str {
        match self {
            ServerSoftware::Vanilla => "vanilla",
            ServerSoftware::Paper => "paper",
            ServerSoftware::Purpur => "purpur",
            ServerSoftware::Folia => "folia",
            ServerSoftware::Fabric => "fabric",
            ServerSoftware::Quilt => "quilt",
            ServerSoftware::Neoforge => "neoforge",
            ServerSoftware::Forge => "forge",
            ServerSoftware::Velocity => "velocity",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "vanilla" => Some(ServerSoftware::Vanilla),
            "paper" => Some(ServerSoftware::Paper),
            "purpur" => Some(ServerSoftware::Purpur),
            "folia" => Some(ServerSoftware::Folia),
            "fabric" => Some(ServerSoftware::Fabric),
            "quilt" => Some(ServerSoftware::Quilt),
            "neoforge" => Some(ServerSoftware::Neoforge),
            "forge" => Some(ServerSoftware::Forge),
            "velocity" => Some(ServerSoftware::Velocity),
            _ => None,
        }
    }

    pub fn is_proxy(self) -> bool {
        matches!(self, ServerSoftware::Velocity)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JvmPreset {
    Aikar,
    Zgc,
    Minimal,
}

impl JvmPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            JvmPreset::Aikar => "aikar",
            JvmPreset::Zgc => "zgc",
            JvmPreset::Minimal => "minimal",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "aikar" => Some(JvmPreset::Aikar),
            "zgc" => Some(JvmPreset::Zgc),
            "minimal" => Some(JvmPreset::Minimal),
            _ => None,
        }
    }
}

/// Parses `1.20.4` -> `(1, 20, 4)` so Java versions can be chosen reliably.
pub fn parse_mc_semver(mc_version: &str) -> Option<(u32, u32, u32)> {
    let base = mc_version.split(['-', '+']).next()?.trim();
    let mut parts = base.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next().unwrap_or("0").parse().ok()?;
    let patch: u32 = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn recommended_java_version(software: ServerSoftware, mc_version: &str) -> i64 {
    if software.is_proxy() {
        return 21;
    }
    let Some((major, minor, patch)) = parse_mc_semver(mc_version) else {
        return 21;
    };
    if major >= 26 {
        25
    } else if (major, minor, patch) >= (1, 20, 5) {
        21
    } else if (major, minor, patch) >= (1, 17, 0) {
        17
    } else {
        8
    }
}

pub fn docker_image_for_java(java_version: i64) -> &'static str {
    match java_version {
        8 => "eclipse-temurin:8-jre-jammy",
        17 => "eclipse-temurin:17-jre-noble",
        25 => "eclipse-temurin:25-jre-noble",
        _ => "eclipse-temurin:21-jre-noble",
    }
}

/// Adds 20% headroom (minimum 512 MB) above `-Xmx` so JVM metaspace and Netty buffers
/// do not trigger silent kernel OOM kills inside strict Docker cgroups.
pub fn calculate_container_memory_mb(jvm_memory_mb: i64) -> i64 {
    let extra = ((jvm_memory_mb as f64) * 0.20).ceil() as i64;
    jvm_memory_mb + extra.max(512)
}

pub fn build_jvm_command(
    memory_mb: i64,
    java_version: i64,
    preset: JvmPreset,
    custom_args: &str,
    startup_jar: &str,
    is_proxy: bool,
    timezone: &str,
) -> Vec<String> {
    let tz = if timezone.trim().is_empty() {
        "Asia/Jakarta"
    } else {
        timezone.trim()
    };
    let mut cmd = vec![
        "java".to_string(),
        format!("-Duser.timezone={tz}"),
        format!("-Xms{memory_mb}M"),
        format!("-Xmx{memory_mb}M"),
    ];

    match preset {
        JvmPreset::Aikar => {
            cmd.extend(
                [
                    "-XX:+UseG1GC",
                    "-XX:+ParallelRefProcEnabled",
                    "-XX:MaxGCPauseMillis=200",
                    "-XX:+UnlockExperimentalVMOptions",
                    "-XX:+DisableExplicitGC",
                    "-XX:+AlwaysPreTouch",
                    "-XX:G1HeapWastePercent=5",
                    "-XX:G1MixedGCCountTarget=4",
                    "-XX:InitiatingHeapOccupancyPercent=15",
                    "-XX:G1MixedGCLiveThresholdPercent=90",
                    "-XX:G1RSetUpdatingPauseTimePercent=5",
                    "-XX:SurvivorRatio=32",
                    "-XX:+PerfDisableSharedMem",
                    "-XX:MaxTenuringThreshold=1",
                ]
                .into_iter()
                .map(str::to_string),
            );
            if memory_mb >= 12288 {
                cmd.extend(
                    [
                        "-XX:G1NewSizePercent=40",
                        "-XX:G1MaxNewSizePercent=50",
                        "-XX:G1HeapRegionSize=16M",
                        "-XX:G1ReservePercent=15",
                    ]
                    .into_iter()
                    .map(str::to_string),
                );
            } else {
                cmd.extend(
                    [
                        "-XX:G1NewSizePercent=30",
                        "-XX:G1MaxNewSizePercent=40",
                        "-XX:G1HeapRegionSize=8M",
                        "-XX:G1ReservePercent=20",
                    ]
                    .into_iter()
                    .map(str::to_string),
                );
            }
        }
        JvmPreset::Zgc => {
            cmd.push("-XX:+UseZGC".to_string());
            if java_version == 21 {
                cmd.push("-XX:+ZGenerational".to_string());
            }
        }
        JvmPreset::Minimal => {}
    }

    for token in custom_args.split_whitespace() {
        cmd.push(token.to_string());
    }

    if startup_jar.starts_with('@') {
        cmd.push(startup_jar.to_string());
    } else {
        cmd.push("-jar".to_string());
        cmd.push(startup_jar.to_string());
    }
    if !is_proxy {
        cmd.push("nogui".to_string());
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_java_versions_and_oom_headroom() {
        assert_eq!(recommended_java_version(ServerSoftware::Paper, "1.12.2"), 8);
        assert_eq!(recommended_java_version(ServerSoftware::Paper, "1.20.4"), 17);
        assert_eq!(recommended_java_version(ServerSoftware::Paper, "1.20.5"), 21);
        assert_eq!(recommended_java_version(ServerSoftware::Fabric, "1.21.4"), 21);
        assert_eq!(recommended_java_version(ServerSoftware::Purpur, "26.3"), 25);
        assert_eq!(recommended_java_version(ServerSoftware::Velocity, "3.4.0"), 21);
        assert_eq!(
            docker_image_for_java(25),
            "eclipse-temurin:25-jre-noble"
        );

        assert_eq!(calculate_container_memory_mb(1024), 1536);
        assert_eq!(calculate_container_memory_mb(4096), 4916);
        assert_eq!(calculate_container_memory_mb(12288), 14746);
    }

    #[test]
    fn builds_aikar_zgc_and_proxy_commands() {
        let aikar_4g = build_jvm_command(4096, 21, JvmPreset::Aikar, "", "server.jar", false, "Asia/Jakarta");
        assert!(aikar_4g.contains(&"-Duser.timezone=Asia/Jakarta".to_string()));
        assert!(aikar_4g.contains(&"-XX:G1NewSizePercent=30".to_string()));
        assert!(aikar_4g.ends_with(&["-jar".into(), "server.jar".into(), "nogui".into()]));

        let aikar_16g = build_jvm_command(16384, 21, JvmPreset::Aikar, "", "server.jar", false, "UTC");
        assert!(aikar_16g.contains(&"-Duser.timezone=UTC".to_string()));
        assert!(aikar_16g.contains(&"-XX:G1NewSizePercent=40".to_string()));

        let zgc = build_jvm_command(6144, 21, JvmPreset::Zgc, "-Dfoo=bar", "server.jar", false, "Asia/Jakarta");
        assert!(zgc.contains(&"-XX:+ZGenerational".to_string()));
        assert!(zgc.contains(&"-Dfoo=bar".to_string()));

        let zgc_25 = build_jvm_command(6144, 25, JvmPreset::Zgc, "", "server.jar", false, "Asia/Jakarta");
        assert!(zgc_25.contains(&"-XX:+UseZGC".to_string()));
        assert!(!zgc_25.contains(&"-XX:+ZGenerational".to_string()));

        let proxy = build_jvm_command(512, 21, JvmPreset::Minimal, "", "server.jar", true, "Asia/Jakarta");
        assert!(!proxy.contains(&"nogui".to_string()));

        let forge_args = build_jvm_command(
            10240,
            17,
            JvmPreset::Aikar,
            "",
            "@libraries/net/minecraftforge/forge/1.18.2-40.2.4/unix_args.txt",
            false,
            "Asia/Jakarta",
        );
        assert!(!forge_args.contains(&"-jar".to_string()));
        assert!(forge_args.contains(&"@libraries/net/minecraftforge/forge/1.18.2-40.2.4/unix_args.txt".to_string()));
        assert_eq!(forge_args.last().map(String::as_str), Some("nogui"));
    }
}

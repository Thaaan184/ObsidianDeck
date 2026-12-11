use futures_util::StreamExt;
use rand::RngCore;
use std::path::Path;
use tokio::io::AsyncWriteExt;

use crate::error::{AppError, AppResult};
use crate::minecraft::catalog::MinecraftCatalog;
use crate::minecraft::versions::ServerSoftware;

pub struct ProvisionedArtifact {
    pub startup_jar: String,
    pub loader_version: Option<String>,
}

pub async fn provision_server_files(
    catalog: &MinecraftCatalog,
    server_dir: &Path,
    software: ServerSoftware,
    mc_version: &str,
    server_name: &str,
    skip_jar_download: bool,
) -> AppResult<ProvisionedArtifact> {
    tokio::fs::create_dir_all(server_dir)
        .await
        .map_err(|e| AppError::Internal(format!("failed to create server directory: {e}")))?;

    tokio::fs::write(server_dir.join("eula.txt"), b"eula=true\n")
        .await
        .map_err(|e| AppError::Internal(format!("failed to write eula.txt: {e}")))?;

    if !software.is_proxy() {
        let mut rcon_bytes = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut rcon_bytes);
        let rcon_password = hex::encode(rcon_bytes);
        let clean_motd = server_name.replace(['\n', '\r'], " ");
        let properties = format!(
            "server-port=25565\n\
             motd={clean_motd}\n\
             max-players=20\n\
             online-mode=true\n\
             enable-rcon=true\n\
             rcon.port=25575\n\
             rcon.password={rcon_password}\n\
             broadcast-console-to-ops=false\n\
             view-distance=10\n"
        );
        tokio::fs::write(server_dir.join("server.properties"), properties.as_bytes())
            .await
            .map_err(|e| AppError::Internal(format!("failed to write server.properties: {e}")))?;
    }

    if skip_jar_download {
        tokio::fs::write(server_dir.join("server.jar"), b"mock-jar")
            .await
            .map_err(|e| AppError::Internal(format!("failed to write mock server.jar: {e}")))?;
        return Ok(ProvisionedArtifact {
            startup_jar: "server.jar".to_string(),
            loader_version: Some("mock".to_string()),
        });
    }

    let resolved = catalog.resolve_download(software, mc_version).await?;
    let jar_path = server_dir.join(&resolved.startup_jar);
    let tmp_path = server_dir.join(format!("{}.tmp", resolved.startup_jar));

    let res = catalog
        .client()
        .get(&resolved.download_url)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("JAR download failed: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::Internal(format!("JAR download returned error: {e}")))?;

    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| AppError::Internal(format!("failed to create temp jar: {e}")))?;

    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| AppError::Internal(format!("JAR stream error: {e}")))?;
        file.write_all(&bytes)
            .await
            .map_err(|e| AppError::Internal(format!("JAR write error: {e}")))?;
    }
    file.flush()
        .await
        .map_err(|e| AppError::Internal(format!("JAR flush error: {e}")))?;

    tokio::fs::rename(&tmp_path, &jar_path)
        .await
        .map_err(|e| AppError::Internal(format!("failed to finalize server.jar: {e}")))?;

    Ok(ProvisionedArtifact {
        startup_jar: resolved.startup_jar,
        loader_version: resolved.loader_version,
    })
}

use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::error::{AppError, AppResult};
use crate::minecraft::versions::{parse_mc_semver, recommended_java_version, ServerSoftware};

#[derive(Debug, Clone, Serialize)]
pub struct CatalogVersionEntry {
    pub version: String,
    pub recommended_java: i64,
    pub stable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SoftwareCatalogResponse {
    pub software: ServerSoftware,
    pub versions: Vec<CatalogVersionEntry>,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedDownload {
    pub download_url: String,
    pub loader_version: Option<String>,
    pub startup_jar: String,
}

struct CachedCatalog {
    fetched_at: Instant,
    payload: SoftwareCatalogResponse,
}

pub struct MinecraftCatalog {
    client: Client,
    cache: Mutex<HashMap<ServerSoftware, CachedCatalog>>,
}

impl Default for MinecraftCatalog {
    fn default() -> Self {
        let client = Client::builder()
            .user_agent("ObsidianDeck/0.1.0 (https://github.com/Thaaan184/ObsidianDeck)")
            .timeout(Duration::from_secs(20))
            .build()
            .expect("reqwest client");
        Self {
            client,
            cache: Mutex::new(HashMap::new()),
        }
    }
}

impl MinecraftCatalog {
    pub fn client(&self) -> &Client {
        &self.client
    }

    pub async fn list_versions(&self, software: ServerSoftware) -> AppResult<SoftwareCatalogResponse> {
        {
            let guard = self.cache.lock().expect("catalog cache poisoned");
            if let Some(cached) = guard.get(&software)
                && cached.fetched_at.elapsed() < Duration::from_secs(600)
            {
                return Ok(cached.payload.clone());
            }
        }

        let response = match software {
            ServerSoftware::Paper | ServerSoftware::Folia | ServerSoftware::Velocity => {
                self.fetch_papermc_project(software).await?
            }
            ServerSoftware::Purpur => self.fetch_purpur().await?,
            ServerSoftware::Vanilla => self.fetch_vanilla().await?,
            ServerSoftware::Fabric => self.fetch_fabric().await?,
            ServerSoftware::Quilt => self.fetch_quilt().await?,
            ServerSoftware::Neoforge => self.fetch_neoforge_curated().await?,
            ServerSoftware::Forge => self.fetch_forge_curated().await?,
        };

        let mut guard = self.cache.lock().expect("catalog cache poisoned");
        guard.insert(
            software,
            CachedCatalog {
                fetched_at: Instant::now(),
                payload: response.clone(),
            },
        );
        Ok(response)
    }

    pub async fn resolve_download(
        &self,
        software: ServerSoftware,
        mc_version: &str,
    ) -> AppResult<ResolvedDownload> {
        match software {
            ServerSoftware::Paper | ServerSoftware::Folia | ServerSoftware::Velocity => {
                self.resolve_papermc_download(software, mc_version).await
            }
            ServerSoftware::Purpur => Ok(ResolvedDownload {
                download_url: format!(
                    "https://api.purpurmc.org/v2/purpur/{mc_version}/latest/download"
                ),
                loader_version: Some("latest".to_string()),
                startup_jar: "server.jar".to_string(),
            }),
            ServerSoftware::Vanilla => self.resolve_vanilla_download(mc_version).await,
            ServerSoftware::Fabric => self.resolve_fabric_download(mc_version).await,
            ServerSoftware::Quilt => Err(AppError::BadRequest(
                "Quilt requires manual installer execution; use Forge, NeoForge, Fabric, Paper, Purpur, Vanilla, or Velocity for instant provisioning.".to_string(),
            )),
            ServerSoftware::Forge => self.resolve_forge_download(mc_version).await,
            ServerSoftware::Neoforge => self.resolve_neoforge_download(mc_version).await,
        }
    }

    async fn resolve_forge_download(&self, mc_version: &str) -> AppResult<ResolvedDownload> {
        #[derive(Deserialize)]
        struct ForgePromos {
            promos: HashMap<String, String>,
        }

        let res = self
            .client
            .get("https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json")
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Forge promotions request failed: {e}")))?
            .error_for_status()
            .map_err(|e| AppError::Internal(format!("Forge promotions error: {e}")))?
            .json::<ForgePromos>()
            .await
            .map_err(|e| AppError::Internal(format!("Forge promotions parse error: {e}")))?;

        let rec_key = format!("{mc_version}-recommended");
        let lat_key = format!("{mc_version}-latest");
        let forge_ver = res
            .promos
            .get(&rec_key)
            .or_else(|| res.promos.get(&lat_key))
            .ok_or_else(|| {
                AppError::BadRequest(format!(
                    "No Forge release found for Minecraft {mc_version}."
                ))
            })?
            .clone();

        let full_ver = format!("{mc_version}-{forge_ver}");
        Ok(ResolvedDownload {
            download_url: format!(
                "https://maven.minecraftforge.net/net/minecraftforge/forge/{full_ver}/forge-{full_ver}-installer.jar"
            ),
            loader_version: Some(forge_ver),
            startup_jar: "forge-installer.jar".to_string(),
        })
    }

    async fn resolve_neoforge_download(&self, mc_version: &str) -> AppResult<ResolvedDownload> {
        #[derive(Deserialize)]
        struct NeoVersions {
            versions: Vec<String>,
        }

        let Some((_, minor, patch)) = crate::minecraft::versions::parse_mc_semver(mc_version) else {
            return Err(AppError::BadRequest(format!(
                "Unsupported Minecraft version '{mc_version}' for NeoForge."
            )));
        };
        let prefix = format!("{minor}.{patch}.");

        let res = self
            .client
            .get("https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge")
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("NeoForge metadata request failed: {e}")))?
            .error_for_status()
            .map_err(|e| AppError::Internal(format!("NeoForge metadata error: {e}")))?
            .json::<NeoVersions>()
            .await
            .map_err(|e| AppError::Internal(format!("NeoForge metadata parse error: {e}")))?;

        let neo_ver = res
            .versions
            .iter()
            .rev()
            .find(|v| v.starts_with(&prefix) && !v.contains("beta"))
            .or_else(|| res.versions.iter().rev().find(|v| v.starts_with(&prefix)))
            .ok_or_else(|| {
                AppError::BadRequest(format!("No NeoForge release found for Minecraft {mc_version}."))
            })?
            .clone();

        Ok(ResolvedDownload {
            download_url: format!(
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/{neo_ver}/neoforge-{neo_ver}-installer.jar"
            ),
            loader_version: Some(neo_ver),
            startup_jar: "neoforge-installer.jar".to_string(),
        })
    }

    async fn fetch_papermc_project(
        &self,
        software: ServerSoftware,
    ) -> AppResult<SoftwareCatalogResponse> {
        #[derive(Deserialize)]
        struct FillProject {
            versions: HashMap<String, Vec<String>>,
        }

        let project = software.as_str();
        let url = format!("https://fill.papermc.io/v3/projects/{project}");
        let res = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("PaperMC Fill API request failed: {e}")))?
            .error_for_status()
            .map_err(|e| AppError::Internal(format!("PaperMC Fill API error: {e}")))?
            .json::<FillProject>()
            .await
            .map_err(|e| AppError::Internal(format!("PaperMC Fill parse error: {e}")))?;

        let versions = parse_fill_v3_versions(software, res.versions);

        Ok(SoftwareCatalogResponse {
            software,
            versions,
            note: None,
        })
    }

    async fn resolve_papermc_download(
        &self,
        software: ServerSoftware,
        mc_version: &str,
    ) -> AppResult<ResolvedDownload> {
        let project = software.as_str();
        let url =
            format!("https://fill.papermc.io/v3/projects/{project}/versions/{mc_version}/builds");
        let builds = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| {
                AppError::BadRequest(format!("Unable to query {project} {mc_version}: {e}"))
            })?
            .error_for_status()
            .map_err(|_| {
                AppError::BadRequest(format!("Version {mc_version} was not found for {project}."))
            })?
            .json::<Vec<FillBuild>>()
            .await
            .map_err(|e| AppError::Internal(format!("PaperMC Fill builds parse error: {e}")))?;

        pick_fill_v3_build(project, mc_version, &builds)
    }

    async fn fetch_purpur(&self) -> AppResult<SoftwareCatalogResponse> {
        #[derive(Deserialize)]
        struct PurpurVersions {
            versions: Vec<String>,
        }

        let res = self
            .client
            .get("https://api.purpurmc.org/v2/purpur")
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Purpur API failed: {e}")))?
            .error_for_status()
            .map_err(|e| AppError::Internal(format!("Purpur API error: {e}")))?
            .json::<PurpurVersions>()
            .await
            .map_err(|e| AppError::Internal(format!("Purpur parse error: {e}")))?;

        let versions = res
            .versions
            .into_iter()
            .rev()
            .take(30)
            .map(|v| CatalogVersionEntry {
                recommended_java: recommended_java_version(ServerSoftware::Purpur, &v),
                stable: true,
                version: v,
            })
            .collect();

        Ok(SoftwareCatalogResponse {
            software: ServerSoftware::Purpur,
            versions,
            note: None,
        })
    }

    async fn fetch_vanilla(&self) -> AppResult<SoftwareCatalogResponse> {
        #[derive(Deserialize)]
        struct MojangManifest {
            versions: Vec<MojangVersion>,
        }
        #[derive(Deserialize)]
        struct MojangVersion {
            id: String,
            #[serde(rename = "type")]
            kind: String,
        }

        let res = self
            .client
            .get("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Mojang manifest failed: {e}")))?
            .error_for_status()
            .map_err(|e| AppError::Internal(format!("Mojang manifest error: {e}")))?
            .json::<MojangManifest>()
            .await
            .map_err(|e| AppError::Internal(format!("Mojang parse error: {e}")))?;

        let versions = res
            .versions
            .into_iter()
            .filter(|v| v.kind == "release")
            .take(30)
            .map(|v| CatalogVersionEntry {
                recommended_java: recommended_java_version(ServerSoftware::Vanilla, &v.id),
                stable: true,
                version: v.id,
            })
            .collect();

        Ok(SoftwareCatalogResponse {
            software: ServerSoftware::Vanilla,
            versions,
            note: None,
        })
    }

    async fn resolve_vanilla_download(&self, mc_version: &str) -> AppResult<ResolvedDownload> {
        #[derive(Deserialize)]
        struct MojangManifest {
            versions: Vec<MojangVersion>,
        }
        #[derive(Deserialize)]
        struct MojangVersion {
            id: String,
            url: String,
        }
        #[derive(Deserialize)]
        struct VersionPackage {
            downloads: VersionDownloads,
        }
        #[derive(Deserialize)]
        struct VersionDownloads {
            server: Option<DownloadEntry>,
        }
        #[derive(Deserialize)]
        struct DownloadEntry {
            url: String,
        }

        let manifest = self
            .client
            .get("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Mojang manifest failed: {e}")))?
            .json::<MojangManifest>()
            .await
            .map_err(|e| AppError::Internal(format!("Mojang parse failed: {e}")))?;

        let entry = manifest
            .versions
            .into_iter()
            .find(|v| v.id == mc_version)
            .ok_or_else(|| AppError::BadRequest(format!("Vanilla version {mc_version} not found.")))?;

        let pkg = self
            .client
            .get(&entry.url)
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Mojang version metadata failed: {e}")))?
            .json::<VersionPackage>()
            .await
            .map_err(|e| AppError::Internal(format!("Mojang version parse failed: {e}")))?;

        let server_dl = pkg
            .downloads
            .server
            .ok_or_else(|| AppError::BadRequest("Selected version has no server JAR.".to_string()))?;

        Ok(ResolvedDownload {
            download_url: server_dl.url,
            loader_version: None,
            startup_jar: "server.jar".to_string(),
        })
    }

    async fn fetch_fabric(&self) -> AppResult<SoftwareCatalogResponse> {
        #[derive(Deserialize)]
        struct FabricGame {
            version: String,
            stable: bool,
        }

        let res = self
            .client
            .get("https://meta.fabricmc.net/v2/versions/game")
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Fabric Meta API failed: {e}")))?
            .error_for_status()
            .map_err(|e| AppError::Internal(format!("Fabric Meta error: {e}")))?
            .json::<Vec<FabricGame>>()
            .await
            .map_err(|e| AppError::Internal(format!("Fabric parse error: {e}")))?;

        let versions = res
            .into_iter()
            .filter(|v| v.stable)
            .take(30)
            .map(|v| CatalogVersionEntry {
                recommended_java: recommended_java_version(ServerSoftware::Fabric, &v.version),
                stable: v.stable,
                version: v.version,
            })
            .collect();

        Ok(SoftwareCatalogResponse {
            software: ServerSoftware::Fabric,
            versions,
            note: None,
        })
    }

    async fn resolve_fabric_download(&self, mc_version: &str) -> AppResult<ResolvedDownload> {
        #[derive(Deserialize)]
        struct FabricEntry {
            version: String,
            stable: bool,
        }

        let loaders: Vec<FabricEntry> = self
            .client
            .get("https://meta.fabricmc.net/v2/versions/loader")
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Fabric loader list failed: {e}")))?
            .json()
            .await
            .map_err(|e| AppError::Internal(format!("Fabric loader parse failed: {e}")))?;

        let installers: Vec<FabricEntry> = self
            .client
            .get("https://meta.fabricmc.net/v2/versions/installer")
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Fabric installer list failed: {e}")))?
            .json()
            .await
            .map_err(|e| AppError::Internal(format!("Fabric installer parse failed: {e}")))?;

        let loader = loaders
            .iter()
            .find(|l| l.stable)
            .or_else(|| loaders.first())
            .ok_or_else(|| AppError::Internal("No Fabric loader version found".to_string()))?;
        let installer = installers
            .iter()
            .find(|i| i.stable)
            .or_else(|| installers.first())
            .ok_or_else(|| AppError::Internal("No Fabric installer version found".to_string()))?;

        Ok(ResolvedDownload {
            download_url: format!(
                "https://meta.fabricmc.net/v2/versions/loader/{mc_version}/{}/{}/server/jar",
                loader.version, installer.version
            ),
            loader_version: Some(loader.version.clone()),
            startup_jar: "server.jar".to_string(),
        })
    }

    async fn fetch_quilt(&self) -> AppResult<SoftwareCatalogResponse> {
        #[derive(Deserialize)]
        struct QuiltGame {
            version: String,
            stable: bool,
        }

        let res = self
            .client
            .get("https://meta.quiltmc.org/v3/versions/game")
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Quilt Meta failed: {e}")))?
            .json::<Vec<QuiltGame>>()
            .await
            .map_err(|e| AppError::Internal(format!("Quilt parse failed: {e}")))?;

        let versions = res
            .into_iter()
            .filter(|v| v.stable)
            .take(20)
            .map(|v| CatalogVersionEntry {
                recommended_java: recommended_java_version(ServerSoftware::Quilt, &v.version),
                stable: v.stable,
                version: v.version,
            })
            .collect();

        Ok(SoftwareCatalogResponse {
            software: ServerSoftware::Quilt,
            versions,
            note: Some("Quilt installer execution is scheduled for Milestone 3.".to_string()),
        })
    }

    async fn fetch_neoforge_curated(&self) -> AppResult<SoftwareCatalogResponse> {
        let versions = ["1.21.4", "1.21.1", "1.20.6", "1.20.4"]
            .into_iter()
            .map(|v| CatalogVersionEntry {
                version: v.to_string(),
                recommended_java: recommended_java_version(ServerSoftware::Neoforge, v),
                stable: true,
            })
            .collect();
        Ok(SoftwareCatalogResponse {
            software: ServerSoftware::Neoforge,
            versions,
            note: Some("NeoForge runs its official installer automatically on first start.".to_string()),
        })
    }

    async fn fetch_forge_curated(&self) -> AppResult<SoftwareCatalogResponse> {
        let versions = ["1.20.1", "1.19.2", "1.18.2", "1.16.5", "1.12.2"]
            .into_iter()
            .map(|v| CatalogVersionEntry {
                version: v.to_string(),
                recommended_java: recommended_java_version(ServerSoftware::Forge, v),
                stable: true,
            })
            .collect();
        Ok(SoftwareCatalogResponse {
            software: ServerSoftware::Forge,
            versions,
            note: Some("Forge runs its official installer automatically on first start.".to_string()),
        })
    }
}

#[derive(Debug, Deserialize)]
struct FillBuild {
    id: i64,
    #[serde(default)]
    channel: String,
    downloads: HashMap<String, FillDownload>,
}

#[derive(Debug, Deserialize)]
struct FillDownload {
    #[allow(dead_code)]
    name: String,
    url: String,
}

fn is_stable_fill_version(version: &str) -> bool {
    !version.contains("SNAPSHOT") && !version.contains("-rc") && !version.contains("-pre")
}

fn parse_fill_v3_versions(
    software: ServerSoftware,
    versions_map: HashMap<String, Vec<String>>,
) -> Vec<CatalogVersionEntry> {
    let mut flat: Vec<String> = versions_map.into_values().flatten().collect();
    flat.sort_by(|a, b| {
        let sa = parse_mc_semver(a).unwrap_or((0, 0, 0));
        let sb = parse_mc_semver(b).unwrap_or((0, 0, 0));
        sb.cmp(&sa)
            .then_with(|| (!b.contains('-')).cmp(&(!a.contains('-'))))
            .then_with(|| b.cmp(a))
    });
    flat.dedup();

    flat.into_iter()
        .take(30)
        .map(|v| CatalogVersionEntry {
            recommended_java: recommended_java_version(software, &v),
            stable: is_stable_fill_version(&v),
            version: v,
        })
        .collect()
}

fn pick_fill_v3_build(
    project: &str,
    mc_version: &str,
    builds: &[FillBuild],
) -> AppResult<ResolvedDownload> {
    let selected = builds
        .iter()
        .filter(|b| b.channel.eq_ignore_ascii_case("STABLE"))
        .max_by_key(|b| b.id)
        .or_else(|| builds.iter().max_by_key(|b| b.id))
        .ok_or_else(|| {
            AppError::BadRequest(format!("No builds published for {project} {mc_version}."))
        })?;

    let download = selected
        .downloads
        .get("server:default")
        .or_else(|| selected.downloads.get("application"))
        .or_else(|| selected.downloads.values().next())
        .ok_or_else(|| {
            AppError::Internal(format!(
                "Build {} for {project} {mc_version} did not include a downloadable server JAR.",
                selected.id
            ))
        })?;

    Ok(ResolvedDownload {
        download_url: download.url.clone(),
        loader_version: Some(format!("build-{}", selected.id)),
        startup_jar: "server.jar".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_fill_v3_versions_newest_and_stable_first() {
        let mut map = HashMap::new();
        map.insert(
            "1.21".to_string(),
            vec!["1.21.4".to_string(), "1.21.11".to_string()],
        );
        map.insert(
            "26.3".to_string(),
            vec!["26.3-rc-3".to_string(), "26.3".to_string()],
        );

        let entries = parse_fill_v3_versions(ServerSoftware::Paper, map);
        let ordered: Vec<&str> = entries.iter().map(|e| e.version.as_str()).collect();
        assert_eq!(ordered, vec!["26.3", "26.3-rc-3", "1.21.11", "1.21.4"]);
        assert_eq!(entries[0].recommended_java, 25);
        assert!(entries[0].stable);
        assert!(!entries[1].stable);
        assert_eq!(entries[2].recommended_java, 21);
    }

    #[test]
    fn picks_latest_stable_fill_v3_build_download() {
        let raw = r#"[
            {
                "id": 133,
                "channel": "EXPERIMENTAL",
                "downloads": {
                    "server:default": {
                        "name": "paper-1.21.11-133.jar",
                        "url": "https://fill-data.papermc.io/v1/objects/exp/paper-1.21.11-133.jar"
                    }
                }
            },
            {
                "id": 132,
                "channel": "STABLE",
                "downloads": {
                    "server:default": {
                        "name": "paper-1.21.11-132.jar",
                        "url": "https://fill-data.papermc.io/v1/objects/stable/paper-1.21.11-132.jar"
                    }
                }
            }
        ]"#;

        let builds: Vec<FillBuild> = serde_json::from_str(raw).expect("parse fill v3 builds");
        let picked = pick_fill_v3_build("paper", "1.21.11", &builds).expect("pick stable build");
        assert_eq!(
            picked.download_url,
            "https://fill-data.papermc.io/v1/objects/stable/paper-1.21.11-132.jar"
        );
        assert_eq!(picked.loader_version.as_deref(), Some("build-132"));
    }
}

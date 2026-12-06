use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::error::{AppError, AppResult};
use crate::minecraft::versions::{recommended_java_version, ServerSoftware};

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
                "Quilt requires installer execution; use Paper, Purpur, Fabric, Vanilla, or Velocity for instant JAR provisioning.".to_string(),
            )),
            ServerSoftware::Neoforge | ServerSoftware::Forge => Err(AppError::BadRequest(
                "Forge and NeoForge installers will be automated in the upcoming modpack installer update; use Fabric, Paper, Purpur, Vanilla, or Velocity right now.".to_string(),
            )),
        }
    }

    async fn fetch_papermc_project(
        &self,
        software: ServerSoftware,
    ) -> AppResult<SoftwareCatalogResponse> {
        #[derive(Deserialize)]
        struct PaperProject {
            versions: Vec<String>,
        }

        let project = software.as_str();
        let url = format!("https://api.papermc.io/v2/projects/{project}");
        let res = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("PaperMC API request failed: {e}")))?
            .error_for_status()
            .map_err(|e| AppError::Internal(format!("PaperMC API error: {e}")))?
            .json::<PaperProject>()
            .await
            .map_err(|e| AppError::Internal(format!("PaperMC parse error: {e}")))?;

        let versions = res
            .versions
            .into_iter()
            .rev()
            .take(30)
            .map(|v| CatalogVersionEntry {
                recommended_java: recommended_java_version(software, &v),
                stable: !v.contains("SNAPSHOT"),
                version: v,
            })
            .collect();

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
        #[derive(Deserialize)]
        struct PaperBuilds {
            builds: Vec<PaperBuild>,
        }
        #[derive(Deserialize)]
        struct PaperBuild {
            build: i64,
            downloads: HashMap<String, PaperDownload>,
        }
        #[derive(Deserialize)]
        struct PaperDownload {
            name: String,
        }

        let project = software.as_str();
        let url = format!("https://api.papermc.io/v2/projects/{project}/versions/{mc_version}/builds");
        let res = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::BadRequest(format!("Unable to query {project} {mc_version}: {e}")))?
            .error_for_status()
            .map_err(|_| AppError::BadRequest(format!("Version {mc_version} was not found for {project}.")))?
            .json::<PaperBuilds>()
            .await
            .map_err(|e| AppError::Internal(format!("PaperMC builds parse error: {e}")))?;

        let latest = res
            .builds
            .last()
            .ok_or_else(|| AppError::BadRequest(format!("No builds published for {project} {mc_version}.")))?;
        let filename = latest
            .downloads
            .get("application")
            .map(|d| d.name.clone())
            .unwrap_or_else(|| format!("{project}-{mc_version}-{}.jar", latest.build));

        Ok(ResolvedDownload {
            download_url: format!(
                "https://api.papermc.io/v2/projects/{project}/versions/{mc_version}/builds/{}/downloads/{filename}",
                latest.build
            ),
            loader_version: Some(format!("build-{}", latest.build)),
            startup_jar: "server.jar".to_string(),
        })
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
            note: Some("NeoForge installer execution is scheduled for Milestone 3 modpack support.".to_string()),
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
            note: Some("Forge installer execution is scheduled for Milestone 3 modpack support.".to_string()),
        })
    }
}

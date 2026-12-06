use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;
use zip::ZipArchive;

use crate::error::{AppError, AppResult};
use crate::minecraft::versions::ServerSoftware;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentSource {
    Modrinth,
    Hangar,
    Spiget,
    Curseforge,
    Modpacks,
}

impl ContentSource {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "modrinth" => Some(Self::Modrinth),
            "hangar" => Some(Self::Hangar),
            "spiget" => Some(Self::Spiget),
            "curseforge" => Some(Self::Curseforge),
            "modpacks" | "modpack" => Some(Self::Modpacks),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Modrinth => "modrinth",
            Self::Hangar => "hangar",
            Self::Spiget => "spiget",
            Self::Curseforge => "curseforge",
            Self::Modpacks => "modpacks",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ContentSearchResult {
    pub source: String,
    pub project_id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    pub icon_url: Option<String>,
    pub external_url: Option<String>,
    pub project_type: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchContentResponse {
    pub configured: bool,
    pub results: Vec<ContentSearchResult>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstalledContentView {
    pub file_name: String,
    pub name: String,
    pub source: String,
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub content_type: String,
    pub enabled: bool,
    pub size_bytes: u64,
    pub installed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallReport {
    pub installed: Vec<InstalledContentView>,
    pub dependencies_installed: Vec<InstalledContentView>,
    pub skipped_client_only: usize,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MrpackEnv {
    server: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MrpackHashes {
    sha512: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MrpackFile {
    path: String,
    #[serde(default)]
    downloads: Vec<String>,
    env: Option<MrpackEnv>,
    hashes: Option<MrpackHashes>,
}

#[derive(Debug, Deserialize)]
struct MrpackIndex {
    name: Option<String>,
    #[serde(default)]
    files: Vec<MrpackFile>,
}

pub fn content_target_for_software(
    software: ServerSoftware,
) -> AppResult<(&'static str, &'static str)> {
    match software {
        ServerSoftware::Paper
        | ServerSoftware::Purpur
        | ServerSoftware::Folia
        | ServerSoftware::Velocity => Ok(("plugins", "plugin")),
        ServerSoftware::Fabric
        | ServerSoftware::Quilt
        | ServerSoftware::Neoforge
        | ServerSoftware::Forge => Ok(("mods", "mod")),
        ServerSoftware::Vanilla => Err(AppError::BadRequest(
            "Vanilla servers do not load plugins or mods. Use Paper, Purpur, or Fabric instead."
                .to_string(),
        )),
    }
}

pub fn sanitize_filename(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 180
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.contains("..")
        || trimmed.starts_with('.')
    {
        return Err(AppError::BadRequest("Invalid file name.".to_string()));
    }
    Ok(trimmed.to_string())
}

pub fn safe_join_relative(base: &Path, rel: &str) -> AppResult<PathBuf> {
    let clean_rel = rel.trim();
    if clean_rel.is_empty()
        || clean_rel.starts_with('/')
        || clean_rel.contains('\0')
        || clean_rel.contains('\\')
    {
        return Err(AppError::BadRequest("Unsafe relative path.".to_string()));
    }
    let mut out = base.to_path_buf();
    let mut pushed = false;
    for comp in Path::new(clean_rel).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s == ".." || s.is_empty() {
                    return Err(AppError::BadRequest("Parent directory traversal is not allowed.".to_string()));
                }
                out.push(seg);
                pushed = true;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(AppError::BadRequest(
                    "Path escapes server workspace root.".to_string(),
                ));
            }
        }
    }
    if !pushed {
        return Err(AppError::BadRequest("Empty target path.".to_string()));
    }
    Ok(out)
}

pub fn verify_jar_magic(bytes: &[u8]) -> AppResult<()> {
    if bytes.len() < 4 || &bytes[0..2] != b"PK" {
        return Err(AppError::BadRequest(
            "Downloaded file is not a valid JAR/ZIP archive.".to_string(),
        ));
    }
    Ok(())
}

fn should_install_mrpack_file(file: &MrpackFile) -> bool {
    !matches!(
        file.env
            .as_ref()
            .and_then(|e| e.server.as_deref())
            .map(str::trim),
        Some("unsupported")
    )
}

#[derive(sqlx::FromRow)]
struct InstalledRow {
    source: String,
    project_id: Option<String>,
    version_id: Option<String>,
    name: String,
    file_name: String,
    content_type: String,
    installed_at: String,
}

pub async fn list_installed_content(
    pool: &SqlitePool,
    server_id: &str,
    server_dir: &Path,
    software: ServerSoftware,
) -> AppResult<(&'static str, &'static str, Vec<InstalledContentView>)> {
    let (dir_name, content_type) = content_target_for_software(software)?;
    let target_dir = server_dir.join(dir_name);
    tokio::fs::create_dir_all(&target_dir)
        .await
        .map_err(|e| AppError::Internal(format!("unable to inspect {dir_name} directory: {e}")))?;

    let rows = sqlx::query_as::<_, InstalledRow>(
        "SELECT source, project_id, version_id, name, file_name, content_type, installed_at
         FROM installed_content WHERE server_id = ?",
    )
    .bind(server_id)
    .fetch_all(pool)
    .await?;

    let mut row_map: HashMap<String, InstalledRow> = rows
        .into_iter()
        .map(|r| (r.file_name.clone(), r))
        .collect();

    let mut items = Vec::new();
    let mut entries = tokio::fs::read_dir(&target_dir)
        .await
        .map_err(|e| AppError::Internal(format!("failed to read {dir_name}: {e}")))?;

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|e| AppError::Internal(format!("failed reading directory entry: {e}")))?
    {
        let meta = match entry.metadata().await {
            Ok(m) if m.is_file() => m,
            _ => continue,
        };
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if !file_name.ends_with(".jar") && !file_name.ends_with(".jar.disabled") {
            continue;
        }
        let enabled = !file_name.ends_with(".jar.disabled");
        let base_jar_name = file_name
            .strip_suffix(".disabled")
            .unwrap_or(&file_name)
            .to_string();

        let matched = row_map
            .remove(&file_name)
            .or_else(|| row_map.remove(&base_jar_name));

        items.push(InstalledContentView {
            name: matched
                .as_ref()
                .map(|m| m.name.clone())
                .unwrap_or_else(|| base_jar_name.trim_end_matches(".jar").to_string()),
            source: matched
                .as_ref()
                .map(|m| m.source.clone())
                .unwrap_or_else(|| "manual".to_string()),
            project_id: matched.as_ref().and_then(|m| m.project_id.clone()),
            version_id: matched.as_ref().and_then(|m| m.version_id.clone()),
            content_type: matched
                .as_ref()
                .map(|m| m.content_type.clone())
                .unwrap_or_else(|| content_type.to_string()),
            enabled,
            size_bytes: meta.len(),
            installed_at: matched.map(|m| m.installed_at),
            file_name,
        });
    }

    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok((dir_name, content_type, items))
}

async fn upsert_installed_row(
    pool: &SqlitePool,
    server_id: &str,
    source: &str,
    project_id: Option<&str>,
    version_id: Option<&str>,
    name: &str,
    file_name: &str,
    content_type: &str,
    enabled: bool,
) -> AppResult<String> {
    let now = Utc::now().to_rfc3339();
    let id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO installed_content (id, server_id, source, project_id, version_id, name, file_name, content_type, enabled, installed_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(server_id, file_name) DO UPDATE SET
            source = excluded.source,
            project_id = excluded.project_id,
            version_id = excluded.version_id,
            name = excluded.name,
            content_type = excluded.content_type,
            enabled = excluded.enabled,
            installed_at = excluded.installed_at",
    )
    .bind(id)
    .bind(server_id)
    .bind(source)
    .bind(project_id)
    .bind(version_id)
    .bind(name)
    .bind(file_name)
    .bind(content_type)
    .bind(if enabled { 1 } else { 0 })
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(now)
}

pub async fn save_uploaded_jar(
    pool: &SqlitePool,
    server_id: &str,
    server_dir: &Path,
    software: ServerSoftware,
    raw_file_name: &str,
    bytes: &[u8],
) -> AppResult<InstalledContentView> {
    let (dir_name, content_type) = content_target_for_software(software)?;
    let file_name = sanitize_filename(raw_file_name)?;
    if !file_name.to_ascii_lowercase().ends_with(".jar") {
        return Err(AppError::BadRequest(
            "Only .jar files can be uploaded directly to mods or plugins.".to_string(),
        ));
    }
    verify_jar_magic(bytes)?;

    let target_dir = server_dir.join(dir_name);
    tokio::fs::create_dir_all(&target_dir)
        .await
        .map_err(|e| AppError::Internal(format!("failed to prepare {dir_name}: {e}")))?;
    let dest = safe_join_relative(&target_dir, &file_name)?;
    tokio::fs::write(&dest, bytes)
        .await
        .map_err(|e| AppError::Internal(format!("failed saving {file_name}: {e}")))?;

    let display = file_name.trim_end_matches(".jar").to_string();
    let installed_at = upsert_installed_row(
        pool,
        server_id,
        "upload",
        None,
        None,
        &display,
        &file_name,
        content_type,
        true,
    )
    .await?;

    Ok(InstalledContentView {
        file_name,
        name: display,
        source: "upload".to_string(),
        project_id: None,
        version_id: None,
        content_type: content_type.to_string(),
        enabled: true,
        size_bytes: bytes.len() as u64,
        installed_at: Some(installed_at),
    })
}

pub async fn toggle_content_file(
    pool: &SqlitePool,
    server_id: &str,
    server_dir: &Path,
    software: ServerSoftware,
    raw_file_name: &str,
) -> AppResult<(String, bool)> {
    let (dir_name, _) = content_target_for_software(software)?;
    let file_name = sanitize_filename(raw_file_name)?;
    let target_dir = server_dir.join(dir_name);
    let src = safe_join_relative(&target_dir, &file_name)?;

    if !src.exists() {
        return Err(AppError::NotFound(format!("{file_name} was not found.")));
    }

    let (next_name, next_enabled) = if let Some(stripped) = file_name.strip_suffix(".disabled") {
        (stripped.to_string(), true)
    } else if file_name.ends_with(".jar") {
        (format!("{file_name}.disabled"), false)
    } else {
        return Err(AppError::BadRequest(
            "Only .jar or .jar.disabled files can be toggled.".to_string(),
        ));
    };

    let dst = safe_join_relative(&target_dir, &next_name)?;
    tokio::fs::rename(&src, &dst)
        .await
        .map_err(|e| AppError::Internal(format!("failed to rename file: {e}")))?;

    sqlx::query(
        "UPDATE installed_content SET file_name = ?, enabled = ? WHERE server_id = ? AND file_name = ?",
    )
    .bind(&next_name)
    .bind(if next_enabled { 1 } else { 0 })
    .bind(server_id)
    .bind(&file_name)
    .execute(pool)
    .await?;

    Ok((next_name, next_enabled))
}

pub async fn delete_content_file(
    pool: &SqlitePool,
    server_id: &str,
    server_dir: &Path,
    software: ServerSoftware,
    raw_file_name: &str,
) -> AppResult<()> {
    let (dir_name, _) = content_target_for_software(software)?;
    let file_name = sanitize_filename(raw_file_name)?;
    let target_dir = server_dir.join(dir_name);
    let path = safe_join_relative(&target_dir, &file_name)?;

    if !path.exists() {
        return Err(AppError::NotFound(format!("{file_name} was not found.")));
    }

    tokio::fs::remove_file(&path)
        .await
        .map_err(|e| AppError::Internal(format!("failed removing {file_name}: {e}")))?;

    sqlx::query("DELETE FROM installed_content WHERE server_id = ? AND file_name = ?")
        .bind(server_id)
        .bind(&file_name)
        .execute(pool)
        .await?;

    Ok(())
}

pub async fn search_content(
    client: &Client,
    software: ServerSoftware,
    mc_version: &str,
    source: ContentSource,
    query: &str,
    offset: usize,
    curseforge_api_key: Option<&str>,
) -> AppResult<SearchContentResponse> {
    let q = query.trim();
    match source {
        ContentSource::Modrinth | ContentSource::Modpacks => {
            search_modrinth(client, software, mc_version, source == ContentSource::Modpacks, q, offset).await
        }
        ContentSource::Hangar => search_hangar(client, software, q, offset).await,
        ContentSource::Spiget => search_spiget(client, q, offset).await,
        ContentSource::Curseforge => search_curseforge(client, software, mc_version, q, offset, curseforge_api_key).await,
    }
}

fn modrinth_facets(software: ServerSoftware, mc_version: &str, is_modpack: bool) -> String {
    if is_modpack {
        let mut facets = vec![vec!["project_type:modpack".to_string()]];
        if !mc_version.trim().is_empty() && !software.is_proxy() {
            facets.push(vec![format!("versions:{mc_version}")]);
        }
        return serde_json::to_string(&facets).unwrap_or_else(|_| "[]".to_string());
    }

    let loader_facet = match software {
        ServerSoftware::Paper | ServerSoftware::Purpur | ServerSoftware::Folia => vec![
            "categories:paper".to_string(),
            "categories:purpur".to_string(),
            "categories:spigot".to_string(),
            "categories:bukkit".to_string(),
        ],
        ServerSoftware::Velocity => vec!["categories:velocity".to_string()],
        ServerSoftware::Fabric => vec!["categories:fabric".to_string()],
        ServerSoftware::Quilt => vec!["categories:quilt".to_string()],
        ServerSoftware::Neoforge => vec!["categories:neoforge".to_string()],
        ServerSoftware::Forge => vec!["categories:forge".to_string()],
        ServerSoftware::Vanilla => vec![],
    };

    let mut facets = Vec::new();
    if !loader_facet.is_empty() {
        facets.push(loader_facet);
    }
    if !mc_version.trim().is_empty() && !software.is_proxy() {
        facets.push(vec![format!("versions:{mc_version}")]);
    }
    serde_json::to_string(&facets).unwrap_or_else(|_| "[]".to_string())
}

async fn search_modrinth(
    client: &Client,
    software: ServerSoftware,
    mc_version: &str,
    is_modpack: bool,
    query: &str,
    offset: usize,
) -> AppResult<SearchContentResponse> {
    #[derive(Deserialize)]
    struct ModrinthSearch {
        hits: Vec<ModrinthHit>,
    }
    #[derive(Deserialize)]
    struct ModrinthHit {
        project_id: String,
        slug: String,
        title: String,
        description: String,
        author: String,
        downloads: u64,
        icon_url: Option<String>,
        project_type: String,
    }

    let facets = modrinth_facets(software, mc_version, is_modpack);
    let resp = client
        .get("https://api.modrinth.com/v2/search")
        .query(&[
            ("query", query.to_string()),
            ("facets", facets),
            ("limit", "20".to_string()),
            ("offset", offset.to_string()),
            ("index", "downloads".to_string()),
        ])
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Modrinth search failed: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::Internal(format!("Modrinth search error: {e}")))?
        .json::<ModrinthSearch>()
        .await
        .map_err(|e| AppError::Internal(format!("Modrinth search parse error: {e}")))?;

    let results = resp
        .hits
        .into_iter()
        .map(|h| ContentSearchResult {
            source: if is_modpack { "modpacks" } else { "modrinth" }.to_string(),
            project_id: h.project_id,
            external_url: Some(format!(
                "https://modrinth.com/{}/{}",
                if h.project_type == "modpack" {
                    "modpack"
                } else if h.project_type == "plugin" {
                    "plugin"
                } else {
                    "mod"
                },
                h.slug
            )),
            slug: h.slug,
            name: h.title,
            description: h.description,
            author: h.author,
            downloads: h.downloads,
            icon_url: h.icon_url.filter(|u| !u.is_empty()),
            project_type: h.project_type,
        })
        .collect();

    Ok(SearchContentResponse {
        configured: true,
        results,
        message: None,
    })
}

async fn search_hangar(
    client: &Client,
    software: ServerSoftware,
    query: &str,
    offset: usize,
) -> AppResult<SearchContentResponse> {
    #[derive(Deserialize)]
    struct HangarSearch {
        result: Vec<HangarProject>,
    }
    #[derive(Deserialize)]
    struct HangarProject {
        name: String,
        namespace: HangarNamespace,
        stats: Option<HangarStats>,
        description: Option<String>,
        #[serde(rename = "avatarUrl")]
        avatar_url: Option<String>,
    }
    #[derive(Deserialize)]
    struct HangarNamespace {
        owner: String,
        slug: String,
    }
    #[derive(Deserialize)]
    struct HangarStats {
        downloads: Option<u64>,
    }

    let platform = if software.is_proxy() { "VELOCITY" } else { "PAPER" };
    let mut params = vec![
        ("limit", "20".to_string()),
        ("offset", offset.to_string()),
        ("platform", platform.to_string()),
        ("sort", "-downloads".to_string()),
    ];
    if !query.is_empty() {
        params.push(("q", query.to_string()));
    }

    let resp = client
        .get("https://hangar.papermc.io/api/v1/projects")
        .query(&params)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Hangar API request failed: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::Internal(format!("Hangar API error: {e}")))?
        .json::<HangarSearch>()
        .await
        .map_err(|e| AppError::Internal(format!("Hangar parse error: {e}")))?;

    let results = resp
        .result
        .into_iter()
        .map(|p| {
            let full_id = format!("{}/{}", p.namespace.owner, p.namespace.slug);
            ContentSearchResult {
                source: "hangar".to_string(),
                project_id: full_id.clone(),
                slug: p.namespace.slug,
                name: p.name,
                description: p.description.unwrap_or_default(),
                author: p.namespace.owner,
                downloads: p.stats.and_then(|s| s.downloads).unwrap_or(0),
                icon_url: p.avatar_url.filter(|u| !u.is_empty()),
                external_url: Some(format!("https://hangar.papermc.io/{full_id}")),
                project_type: "plugin".to_string(),
            }
        })
        .collect();

    Ok(SearchContentResponse {
        configured: true,
        results,
        message: None,
    })
}

async fn search_spiget(
    client: &Client,
    query: &str,
    offset: usize,
) -> AppResult<SearchContentResponse> {
    #[derive(Deserialize)]
    struct SpigetResource {
        id: i64,
        name: String,
        tag: Option<String>,
        downloads: Option<u64>,
        icon: Option<SpigetIcon>,
        external: Option<bool>,
    }
    #[derive(Deserialize)]
    struct SpigetIcon {
        url: Option<String>,
    }

    let page = (offset / 20) + 1;
    let url = if query.is_empty() {
        format!("https://api.spiget.org/v2/resources/free?sort=-downloads&size=20&page={page}")
    } else {
        let encoded: String = urlencoding_component(query);
        format!("https://api.spiget.org/v2/search/resources/{encoded}?size=20&page={page}")
    };

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Spiget request failed: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::Internal(format!("Spiget error: {e}")))?
        .json::<Vec<SpigetResource>>()
        .await
        .map_err(|e| AppError::Internal(format!("Spiget parse error: {e}")))?;

    let results = resp
        .into_iter()
        .filter(|r| !r.external.unwrap_or(false))
        .map(|r| {
            let icon_url = r.icon.and_then(|i| i.url).and_then(|u| {
                let clean = u.trim();
                if clean.is_empty() {
                    None
                } else if clean.starts_with("http") {
                    Some(clean.to_string())
                } else {
                    Some(format!("https://www.spigotmc.org/{}", clean.trim_start_matches('/')))
                }
            });
            ContentSearchResult {
                source: "spiget".to_string(),
                project_id: r.id.to_string(),
                slug: r.id.to_string(),
                name: r.name,
                description: r.tag.unwrap_or_default(),
                author: "SpigotMC".to_string(),
                downloads: r.downloads.unwrap_or(0),
                icon_url,
                external_url: Some(format!("https://www.spigotmc.org/resources/{}", r.id)),
                project_type: "plugin".to_string(),
            }
        })
        .collect();

    Ok(SearchContentResponse {
        configured: true,
        results,
        message: None,
    })
}

async fn search_curseforge(
    client: &Client,
    software: ServerSoftware,
    mc_version: &str,
    query: &str,
    offset: usize,
    api_key: Option<&str>,
) -> AppResult<SearchContentResponse> {
    let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) else {
        return Ok(SearchContentResponse {
            configured: false,
            results: Vec::new(),
            message: Some(
                "Add a CurseForge API key in Settings to browse and install from CurseForge."
                    .to_string(),
            ),
        });
    };

    #[derive(Deserialize)]
    struct CfResponse {
        data: Vec<CfMod>,
    }
    #[derive(Deserialize)]
    struct CfMod {
        id: i64,
        slug: String,
        name: String,
        summary: Option<String>,
        #[serde(rename = "downloadCount")]
        download_count: Option<f64>,
        authors: Option<Vec<CfAuthor>>,
        logo: Option<CfLogo>,
        links: Option<CfLinks>,
    }
    #[derive(Deserialize)]
    struct CfAuthor {
        name: String,
    }
    #[derive(Deserialize)]
    struct CfLogo {
        #[serde(rename = "thumbnailUrl")]
        thumbnail_url: Option<String>,
    }
    #[derive(Deserialize)]
    struct CfLinks {
        #[serde(rename = "websiteUrl")]
        website_url: Option<String>,
    }

    let mut params = vec![
        ("gameId", "432".to_string()),
        ("pageSize", "20".to_string()),
        ("index", offset.to_string()),
        ("sortField", "2".to_string()),
        ("sortOrder", "desc".to_string()),
    ];
    if !query.is_empty() {
        params.push(("searchFilter", query.to_string()));
    }
    if !mc_version.trim().is_empty() && !software.is_proxy() {
        params.push(("gameVersion", mc_version.to_string()));
    }
    let class_id = match software {
        ServerSoftware::Paper | ServerSoftware::Purpur | ServerSoftware::Folia => "5",
        _ => "6",
    };
    params.push(("classId", class_id.to_string()));

    let resp = client
        .get("https://api.curseforge.com/v1/mods/search")
        .header("x-api-key", key)
        .query(&params)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("CurseForge request failed: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::BadRequest(format!("CurseForge API error (check API key): {e}")))?
        .json::<CfResponse>()
        .await
        .map_err(|e| AppError::Internal(format!("CurseForge parse error: {e}")))?;

    let results = resp
        .data
        .into_iter()
        .map(|m| ContentSearchResult {
            source: "curseforge".to_string(),
            project_id: m.id.to_string(),
            slug: m.slug,
            name: m.name,
            description: m.summary.unwrap_or_default(),
            author: m
                .authors
                .and_then(|mut a| a.drain(..).next())
                .map(|a| a.name)
                .unwrap_or_else(|| "CurseForge".to_string()),
            downloads: m.download_count.unwrap_or(0.0).round() as u64,
            icon_url: m.logo.and_then(|l| l.thumbnail_url),
            external_url: m.links.and_then(|l| l.website_url),
            project_type: if class_id == "5" { "plugin" } else { "mod" }.to_string(),
        })
        .collect();

    Ok(SearchContentResponse {
        configured: true,
        results,
        message: None,
    })
}

pub async fn install_content_from_source(
    client: &Client,
    pool: &SqlitePool,
    server_id: &str,
    server_dir: &Path,
    software: ServerSoftware,
    mc_version: &str,
    source: ContentSource,
    project_id: &str,
    display_name: Option<&str>,
    curseforge_api_key: Option<&str>,
) -> AppResult<InstallReport> {
    let (dir_name, content_type) = content_target_for_software(software)?;
    let target_dir = server_dir.join(dir_name);
    tokio::fs::create_dir_all(&target_dir)
        .await
        .map_err(|e| AppError::Internal(format!("failed creating {dir_name}: {e}")))?;

    match source {
        ContentSource::Modpacks => {
            install_modrinth_modpack(client, pool, server_id, server_dir, software, project_id).await
        }
        ContentSource::Modrinth => {
            let mut visited = HashSet::new();
            let mut all_installed = Vec::new();
            install_modrinth_project_recursive(
                client,
                pool,
                server_id,
                &target_dir,
                software,
                mc_version,
                content_type,
                project_id,
                display_name,
                0,
                &mut visited,
                &mut all_installed,
            )
            .await?;

            let primary = if all_installed.is_empty() {
                Vec::new()
            } else {
                vec![all_installed.remove(0)]
            };
            Ok(InstallReport {
                installed: primary,
                dependencies_installed: all_installed,
                skipped_client_only: 0,
                note: None,
            })
        }
        ContentSource::Hangar => {
            let item = install_hangar_project(
                client,
                pool,
                server_id,
                &target_dir,
                software,
                content_type,
                project_id,
                display_name,
            )
            .await?;
            Ok(InstallReport {
                installed: vec![item],
                dependencies_installed: Vec::new(),
                skipped_client_only: 0,
                note: None,
            })
        }
        ContentSource::Spiget => {
            let item = install_spiget_resource(
                client,
                pool,
                server_id,
                &target_dir,
                content_type,
                project_id,
                display_name,
            )
            .await?;
            Ok(InstallReport {
                installed: vec![item],
                dependencies_installed: Vec::new(),
                skipped_client_only: 0,
                note: None,
            })
        }
        ContentSource::Curseforge => {
            let item = install_curseforge_mod(
                client,
                pool,
                server_id,
                &target_dir,
                mc_version,
                content_type,
                project_id,
                display_name,
                curseforge_api_key,
            )
            .await?;
            Ok(InstallReport {
                installed: vec![item],
                dependencies_installed: Vec::new(),
                skipped_client_only: 0,
                note: None,
            })
        }
    }
}

#[derive(Deserialize)]
struct ModrinthVersion {
    id: String,
    #[serde(default)]
    files: Vec<ModrinthFile>,
    #[serde(default)]
    dependencies: Vec<ModrinthDependency>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    game_versions: Vec<String>,
}

#[derive(Deserialize)]
struct ModrinthFile {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    size: Option<u64>,
}

#[derive(Deserialize)]
struct ModrinthDependency {
    project_id: Option<String>,
    dependency_type: String,
}

fn modrinth_loader_candidates(software: ServerSoftware) -> &'static [&'static str] {
    match software {
        ServerSoftware::Paper | ServerSoftware::Purpur | ServerSoftware::Folia => {
            &["paper", "purpur", "spigot", "bukkit", "folia"]
        }
        ServerSoftware::Velocity => &["velocity"],
        ServerSoftware::Fabric => &["fabric"],
        ServerSoftware::Quilt => &["quilt", "fabric"],
        ServerSoftware::Neoforge => &["neoforge"],
        ServerSoftware::Forge => &["forge"],
        ServerSoftware::Vanilla => &[],
    }
}

#[allow(clippy::too_many_arguments)]
fn install_modrinth_project_recursive<'a>(
    client: &'a Client,
    pool: &'a SqlitePool,
    server_id: &'a str,
    target_dir: &'a Path,
    software: ServerSoftware,
    mc_version: &'a str,
    content_type: &'a str,
    project_id: &'a str,
    display_name: Option<&'a str>,
    depth: u8,
    visited: &'a mut HashSet<String>,
    out: &'a mut Vec<InstalledContentView>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = AppResult<()>> + Send + 'a>> {
    Box::pin(async move {
        if !visited.insert(project_id.to_string()) || depth > 2 {
            return Ok(());
        }

        let existing: Option<(String,)> = sqlx::query_as(
            "SELECT file_name FROM installed_content WHERE server_id = ? AND source = 'modrinth' AND project_id = ?",
        )
        .bind(server_id)
        .bind(project_id)
        .fetch_optional(pool)
        .await?;
        if depth > 0 && existing.is_some() {
            return Ok(());
        }

        let url = format!("https://api.modrinth.com/v2/project/{project_id}/version");
        let versions = client
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Modrinth version lookup failed: {e}")))?
            .error_for_status()
            .map_err(|_| AppError::BadRequest(format!("Modrinth project '{project_id}' was not found.")))?
            .json::<Vec<ModrinthVersion>>()
            .await
            .map_err(|e| AppError::Internal(format!("Modrinth version parse error: {e}")))?;

        let loaders = modrinth_loader_candidates(software);
        let picked = versions
            .iter()
            .find(|v| {
                let loader_ok = loaders.is_empty()
                    || v.loaders.iter().any(|l| loaders.contains(&l.as_str()));
                let ver_ok = software.is_proxy()
                    || mc_version.trim().is_empty()
                    || v.game_versions.iter().any(|gv| gv == mc_version);
                loader_ok && ver_ok
            })
            .or_else(|| {
                versions.iter().find(|v| {
                    loaders.is_empty() || v.loaders.iter().any(|l| loaders.contains(&l.as_str()))
                })
            })
            .or_else(|| versions.first())
            .ok_or_else(|| {
                AppError::BadRequest("No downloadable files published for this Modrinth project.".to_string())
            })?;

        let file = picked
            .files
            .iter()
            .find(|f| f.primary && f.filename.ends_with(".jar"))
            .or_else(|| picked.files.iter().find(|f| f.filename.ends_with(".jar")))
            .ok_or_else(|| {
                AppError::BadRequest("Selected Modrinth version does not contain a .jar file.".to_string())
            })?;

        let bytes = download_bytes(client, &file.url).await?;
        verify_jar_magic(&bytes)?;

        let file_name = sanitize_filename(&file.filename)?;
        let dest = safe_join_relative(target_dir, &file_name)?;
        tokio::fs::write(&dest, &bytes)
            .await
            .map_err(|e| AppError::Internal(format!("failed writing {file_name}: {e}")))?;

        let name = display_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| file_name.trim_end_matches(".jar").to_string());

        let installed_at = upsert_installed_row(
            pool,
            server_id,
            "modrinth",
            Some(project_id),
            Some(&picked.id),
            &name,
            &file_name,
            content_type,
            true,
        )
        .await?;

        out.push(InstalledContentView {
            file_name,
            name,
            source: "modrinth".to_string(),
            project_id: Some(project_id.to_string()),
            version_id: Some(picked.id.clone()),
            content_type: content_type.to_string(),
            enabled: true,
            size_bytes: file.size.unwrap_or(bytes.len() as u64),
            installed_at: Some(installed_at),
        });

        for dep in &picked.dependencies {
            if dep.dependency_type == "required"
                && let Some(ref dep_id) = dep.project_id
            {
                let _ = install_modrinth_project_recursive(
                    client,
                    pool,
                    server_id,
                    target_dir,
                    software,
                    mc_version,
                    content_type,
                    dep_id,
                    None,
                    depth + 1,
                    visited,
                    out,
                )
                .await;
            }
        }

        Ok(())
    })
}

async fn install_modrinth_modpack(
    client: &Client,
    pool: &SqlitePool,
    server_id: &str,
    server_dir: &Path,
    software: ServerSoftware,
    project_id: &str,
) -> AppResult<InstallReport> {
    let url = format!("https://api.modrinth.com/v2/project/{project_id}/version");
    let versions = client
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Modrinth modpack lookup failed: {e}")))?
        .error_for_status()
        .map_err(|_| AppError::BadRequest(format!("Modpack '{project_id}' was not found.")))?
        .json::<Vec<ModrinthVersion>>()
        .await
        .map_err(|e| AppError::Internal(format!("Modpack version parse error: {e}")))?;

    let latest = versions.first().ok_or_else(|| {
        AppError::BadRequest("No modpack versions published for this project.".to_string())
    })?;
    let mrpack = latest
        .files
        .iter()
        .find(|f| f.filename.ends_with(".mrpack"))
        .ok_or_else(|| AppError::BadRequest("Modpack version does not include a .mrpack file.".to_string()))?;

    let bytes = download_bytes(client, &mrpack.url).await?;
    install_mrpack_bytes(client, pool, server_id, server_dir, software, &bytes).await
}

async fn install_hangar_project(
    client: &Client,
    pool: &SqlitePool,
    server_id: &str,
    target_dir: &Path,
    software: ServerSoftware,
    content_type: &str,
    project_id: &str,
    display_name: Option<&str>,
) -> AppResult<InstalledContentView> {
    #[derive(Deserialize)]
    struct HangarVersions {
        result: Vec<HangarVersion>,
    }
    #[derive(Deserialize)]
    struct HangarVersion {
        name: String,
        downloads: HashMap<String, HangarDownload>,
    }
    #[derive(Deserialize)]
    struct HangarDownload {
        #[serde(rename = "downloadUrl")]
        download_url: Option<String>,
        #[serde(rename = "externalUrl")]
        external_url: Option<String>,
        #[serde(rename = "fileInfo")]
        file_info: Option<HangarFileInfo>,
    }
    #[derive(Deserialize)]
    struct HangarFileInfo {
        name: Option<String>,
    }

    let slug_or_path = project_id.trim_matches('/');
    let api_path = format!("https://hangar.papermc.io/api/v1/projects/{slug_or_path}/versions?limit=15");

    let resp = client
        .get(&api_path)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Hangar version request failed: {e}")))?
        .error_for_status()
        .map_err(|_| AppError::BadRequest(format!("Hangar project '{project_id}' was not found.")))?
        .json::<HangarVersions>()
        .await
        .map_err(|e| AppError::Internal(format!("Hangar version parse error: {e}")))?;

    let platform = if software.is_proxy() { "VELOCITY" } else { "PAPER" };
    let (version_name, dl) = resp
        .result
        .iter()
        .find_map(|v| v.downloads.get(platform).map(|d| (v.name.clone(), d)))
        .ok_or_else(|| {
            AppError::BadRequest(format!("No {platform} build published on Hangar for '{project_id}'."))
        })?;

    let download_url = dl
        .download_url
        .as_deref()
        .or(dl.external_url.as_deref())
        .ok_or_else(|| {
            AppError::BadRequest("Selected Hangar release does not expose a direct download URL.".to_string())
        })?;

    let bytes = download_bytes(client, download_url).await?;
    verify_jar_magic(&bytes)?;

    let raw_name = dl
        .file_info
        .as_ref()
        .and_then(|f| f.name.as_deref())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let short = project_id.rsplit('/').next().unwrap_or(project_id);
            format!("{short}-{version_name}.jar")
        });
    let file_name = sanitize_filename(&raw_name)?;
    let dest = safe_join_relative(target_dir, &file_name)?;
    tokio::fs::write(&dest, &bytes)
        .await
        .map_err(|e| AppError::Internal(format!("failed writing {file_name}: {e}")))?;

    let name = display_name
        .map(str::to_string)
        .unwrap_or_else(|| file_name.trim_end_matches(".jar").to_string());

    let installed_at = upsert_installed_row(
        pool,
        server_id,
        "hangar",
        Some(project_id),
        Some(&version_name),
        &name,
        &file_name,
        content_type,
        true,
    )
    .await?;

    Ok(InstalledContentView {
        file_name,
        name,
        source: "hangar".to_string(),
        project_id: Some(project_id.to_string()),
        version_id: Some(version_name),
        content_type: content_type.to_string(),
        enabled: true,
        size_bytes: bytes.len() as u64,
        installed_at: Some(installed_at),
    })
}

async fn install_spiget_resource(
    client: &Client,
    pool: &SqlitePool,
    server_id: &str,
    target_dir: &Path,
    content_type: &str,
    resource_id: &str,
    display_name: Option<&str>,
) -> AppResult<InstalledContentView> {
    let bytes = download_bytes(
        client,
        &format!("https://api.spiget.org/v2/resources/{resource_id}/download"),
    )
    .await?;
    if verify_jar_magic(&bytes).is_err() {
        return Err(AppError::BadRequest(
            "This SpigotMC resource uses an external download link instead of a direct JAR. Download it manually and upload via Upload .jar."
                .to_string(),
        ));
    }

    let safe_base: String = display_name
        .unwrap_or(resource_id)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let file_name = sanitize_filename(&format!(
        "{}-{}.jar",
        safe_base.trim_matches('-'),
        resource_id
    ))?;
    let dest = safe_join_relative(target_dir, &file_name)?;
    tokio::fs::write(&dest, &bytes)
        .await
        .map_err(|e| AppError::Internal(format!("failed writing {file_name}: {e}")))?;

    let name = display_name
        .map(str::to_string)
        .unwrap_or_else(|| format!("Spigot #{resource_id}"));

    let installed_at = upsert_installed_row(
        pool,
        server_id,
        "spiget",
        Some(resource_id),
        None,
        &name,
        &file_name,
        content_type,
        true,
    )
    .await?;

    Ok(InstalledContentView {
        file_name,
        name,
        source: "spiget".to_string(),
        project_id: Some(resource_id.to_string()),
        version_id: None,
        content_type: content_type.to_string(),
        enabled: true,
        size_bytes: bytes.len() as u64,
        installed_at: Some(installed_at),
    })
}

async fn install_curseforge_mod(
    client: &Client,
    pool: &SqlitePool,
    server_id: &str,
    target_dir: &Path,
    mc_version: &str,
    content_type: &str,
    mod_id: &str,
    display_name: Option<&str>,
    api_key: Option<&str>,
) -> AppResult<InstalledContentView> {
    let key = api_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| {
            AppError::BadRequest("CurseForge API key is not configured in Settings.".to_string())
        })?;

    #[derive(Deserialize)]
    struct CfFilesResp {
        data: Vec<CfFile>,
    }
    #[derive(Deserialize)]
    struct CfFile {
        id: i64,
        #[serde(rename = "fileName")]
        file_name: String,
        #[serde(rename = "downloadUrl")]
        download_url: Option<String>,
    }

    let url = format!("https://api.curseforge.com/v1/mods/{mod_id}/files");
    let mut query = vec![("pageSize", "20".to_string())];
    if !mc_version.trim().is_empty() {
        query.push(("gameVersion", mc_version.to_string()));
    }
    let resp = client
        .get(&url)
        .header("x-api-key", key)
        .query(&query)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("CurseForge files lookup failed: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::BadRequest(format!("CurseForge error: {e}")))?
        .json::<CfFilesResp>()
        .await
        .map_err(|e| AppError::Internal(format!("CurseForge files parse error: {e}")))?;

    let file = resp
        .data
        .iter()
        .find(|f| f.download_url.as_ref().is_some_and(|u| !u.is_empty()))
        .ok_or_else(|| {
            AppError::BadRequest(
                "Author disabled third-party downloads for this CurseForge file. Download manually and upload via Upload .jar."
                    .to_string(),
            )
        })?;

    let dl_url = file.download_url.as_deref().unwrap_or_default();
    let bytes = download_bytes(client, dl_url).await?;
    verify_jar_magic(&bytes)?;

    let file_name = sanitize_filename(&file.file_name)?;
    let dest = safe_join_relative(target_dir, &file_name)?;
    tokio::fs::write(&dest, &bytes)
        .await
        .map_err(|e| AppError::Internal(format!("failed writing {file_name}: {e}")))?;

    let name = display_name
        .map(str::to_string)
        .unwrap_or_else(|| file_name.trim_end_matches(".jar").to_string());
    let vid = file.id.to_string();

    let installed_at = upsert_installed_row(
        pool,
        server_id,
        "curseforge",
        Some(mod_id),
        Some(&vid),
        &name,
        &file_name,
        content_type,
        true,
    )
    .await?;

    Ok(InstalledContentView {
        file_name,
        name,
        source: "curseforge".to_string(),
        project_id: Some(mod_id.to_string()),
        version_id: Some(vid),
        content_type: content_type.to_string(),
        enabled: true,
        size_bytes: bytes.len() as u64,
        installed_at: Some(installed_at),
    })
}

pub async fn install_geyser_crossplay(
    client: &Client,
    pool: &SqlitePool,
    server_id: &str,
    server_dir: &Path,
    software: ServerSoftware,
) -> AppResult<InstallReport> {
    let (dir_name, content_type, platform, geyser_file, floodgate_file) = match software {
        ServerSoftware::Paper | ServerSoftware::Purpur | ServerSoftware::Folia => (
            "plugins",
            "plugin",
            "spigot",
            "Geyser-Spigot.jar",
            Some("floodgate-spigot.jar"),
        ),
        ServerSoftware::Velocity => (
            "plugins",
            "plugin",
            "velocity",
            "Geyser-Velocity.jar",
            Some("floodgate-velocity.jar"),
        ),
        ServerSoftware::Fabric => ("mods", "mod", "fabric", "Geyser-Fabric.jar", None),
        _ => {
            return Err(AppError::BadRequest(
                "One-click GeyserMC crossplay supports Paper, Purpur, Folia, Velocity, and Fabric servers."
                    .to_string(),
            ));
        }
    };

    let target_dir = server_dir.join(dir_name);
    tokio::fs::create_dir_all(&target_dir)
        .await
        .map_err(|e| AppError::Internal(format!("failed creating {dir_name}: {e}")))?;

    let geyser_url = format!(
        "https://download.geysermc.org/v2/projects/geyser/versions/latest/builds/latest/downloads/{platform}"
    );
    let geyser_bytes = download_bytes(client, &geyser_url).await?;
    verify_jar_magic(&geyser_bytes)?;
    tokio::fs::write(target_dir.join(geyser_file), &geyser_bytes)
        .await
        .map_err(|e| AppError::Internal(format!("failed saving {geyser_file}: {e}")))?;

    let geyser_at = upsert_installed_row(
        pool,
        server_id,
        "geysermc",
        Some("geyser"),
        Some("latest"),
        "GeyserMC",
        geyser_file,
        content_type,
        true,
    )
    .await?;

    let mut installed = vec![InstalledContentView {
        file_name: geyser_file.to_string(),
        name: "GeyserMC".to_string(),
        source: "geysermc".to_string(),
        project_id: Some("geyser".to_string()),
        version_id: Some("latest".to_string()),
        content_type: content_type.to_string(),
        enabled: true,
        size_bytes: geyser_bytes.len() as u64,
        installed_at: Some(geyser_at),
    }];

    let mut note = None;
    if let Some(fg_file) = floodgate_file {
        let fg_url = format!(
            "https://download.geysermc.org/v2/projects/floodgate/versions/latest/builds/latest/downloads/{platform}"
        );
        match download_bytes(client, &fg_url).await {
            Ok(fg_bytes) if verify_jar_magic(&fg_bytes).is_ok() => {
                tokio::fs::write(target_dir.join(fg_file), &fg_bytes)
                    .await
                    .map_err(|e| AppError::Internal(format!("failed saving {fg_file}: {e}")))?;
                let fg_at = upsert_installed_row(
                    pool,
                    server_id,
                    "geysermc",
                    Some("floodgate"),
                    Some("latest"),
                    "Floodgate",
                    fg_file,
                    content_type,
                    true,
                )
                .await?;
                installed.push(InstalledContentView {
                    file_name: fg_file.to_string(),
                    name: "Floodgate".to_string(),
                    source: "geysermc".to_string(),
                    project_id: Some("floodgate".to_string()),
                    version_id: Some("latest".to_string()),
                    content_type: content_type.to_string(),
                    enabled: true,
                    size_bytes: fg_bytes.len() as u64,
                    installed_at: Some(fg_at),
                });
            }
            _ => {
                note = Some(
                    "GeyserMC was installed; Floodgate companion download was skipped or unavailable."
                        .to_string(),
                );
            }
        }
    } else {
        note = Some("Geyser-Fabric installed. Restart the server to generate Bedrock config and listen on UDP 19132.".to_string());
    }

    sqlx::query("UPDATE servers SET bedrock_enabled = 1, updated_at = ? WHERE id = ?")
        .bind(Utc::now().to_rfc3339())
        .bind(server_id)
        .execute(pool)
        .await?;

    Ok(InstallReport {
        installed,
        dependencies_installed: Vec::new(),
        skipped_client_only: 0,
        note,
    })
}

pub async fn install_mrpack_bytes(
    client: &Client,
    pool: &SqlitePool,
    server_id: &str,
    server_dir: &Path,
    software: ServerSoftware,
    mrpack_bytes: &[u8],
) -> AppResult<InstallReport> {
    let (_, content_type) = content_target_for_software(software)?;

    let (index, overrides): (MrpackIndex, Vec<(String, Vec<u8>)>) = {
        let mut archive = ZipArchive::new(Cursor::new(mrpack_bytes))
            .map_err(|e| AppError::BadRequest(format!("Invalid .mrpack archive: {e}")))?;

        let mut index_file = archive
            .by_name("modrinth.index.json")
            .map_err(|_| AppError::BadRequest("Archive is missing modrinth.index.json.".to_string()))?;
        let mut index_json = String::new();
        index_file
            .read_to_string(&mut index_json)
            .map_err(|e| AppError::BadRequest(format!("Unable to read modrinth.index.json: {e}")))?;
        let index: MrpackIndex = serde_json::from_str(&index_json)
            .map_err(|e| AppError::BadRequest(format!("Invalid modrinth.index.json: {e}")))?;
        drop(index_file);

        let mut extracted = Vec::new();
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| AppError::BadRequest(format!("Failed reading archive entry: {e}")))?;
            if entry.is_dir() {
                continue;
            }
            let entry_name = entry.name().to_string();
            let stripped = entry_name
                .strip_prefix("server-overrides/")
                .or_else(|| entry_name.strip_prefix("overrides/"));
            if let Some(rel) = stripped
                && !rel.is_empty()
            {
                let mut buf = Vec::new();
                entry
                    .read_to_end(&mut buf)
                    .map_err(|e| AppError::BadRequest(format!("Failed extracting override '{rel}': {e}")))?;
                extracted.push((rel.to_string(), buf));
            }
        }
        (index, extracted)
    };

    let mut installed = Vec::new();
    let mut skipped_client_only = 0usize;

    for file in index.files {
        if !should_install_mrpack_file(&file) {
            skipped_client_only += 1;
            continue;
        }
        let Some(url) = file.downloads.first() else {
            continue;
        };
        let dest = safe_join_relative(server_dir, &file.path)?;
        let bytes = download_bytes(client, url).await?;
        if let Some(expected_sha512) = file.hashes.as_ref().and_then(|h| h.sha512.as_deref()) {
            let digest = hex::encode(Sha512::digest(&bytes));
            if !digest.eq_ignore_ascii_case(expected_sha512) {
                return Err(AppError::BadRequest(format!(
                    "SHA-512 verification failed for '{}'.",
                    file.path
                )));
            }
        }
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| AppError::Internal(format!("failed creating parent dir: {e}")))?;
        }
        tokio::fs::write(&dest, &bytes)
            .await
            .map_err(|e| AppError::Internal(format!("failed writing '{}': {e}", file.path)))?;

        if (file.path.starts_with("mods/") || file.path.starts_with("plugins/"))
            && file.path.ends_with(".jar")
            && let Some(fname) = Path::new(&file.path).file_name().and_then(|s| s.to_str())
        {
            let clean_name = sanitize_filename(fname)?;
            let display = clean_name.trim_end_matches(".jar").to_string();
            let installed_at = upsert_installed_row(
                pool,
                server_id,
                "modpacks",
                None,
                None,
                &display,
                &clean_name,
                content_type,
                true,
            )
            .await?;
            installed.push(InstalledContentView {
                file_name: clean_name,
                name: display,
                source: "modpacks".to_string(),
                project_id: None,
                version_id: None,
                content_type: content_type.to_string(),
                enabled: true,
                size_bytes: bytes.len() as u64,
                installed_at: Some(installed_at),
            });
        }
    }

    for (rel, data) in &overrides {
        let dest = safe_join_relative(server_dir, rel)?;
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| AppError::Internal(format!("failed creating override dir: {e}")))?;
        }
        tokio::fs::write(&dest, data)
            .await
            .map_err(|e| AppError::Internal(format!("failed writing override '{rel}': {e}")))?;
    }

    let pack_title = index.name.unwrap_or_else(|| "Modpack".to_string());
    Ok(InstallReport {
        installed,
        dependencies_installed: Vec::new(),
        skipped_client_only,
        note: Some(format!(
            "Imported {pack_title}: applied {} override file(s), skipped {skipped_client_only} client-only mod(s).",
            overrides.len()
        )),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerPackExtractReport {
    pub files_extracted: usize,
    pub mods_registered: usize,
    pub stripped_prefix: Option<String>,
}

pub async fn install_serverpack_from_url(
    client: &Client,
    pool: &SqlitePool,
    server_id: &str,
    server_dir: &Path,
    software: ServerSoftware,
    raw_url: &str,
) -> AppResult<ServerPackExtractReport> {
    let url = raw_url.trim();
    if !url.starts_with("https://") {
        return Err(AppError::BadRequest(
            "Server pack URL must begin with https://.".to_string(),
        ));
    }
    let bytes = download_bytes(client, url).await?;
    extract_serverpack_zip(pool, server_id, server_dir, software, &bytes).await
}

pub async fn extract_serverpack_zip(
    pool: &SqlitePool,
    server_id: &str,
    server_dir: &Path,
    software: ServerSoftware,
    zip_bytes: &[u8],
) -> AppResult<ServerPackExtractReport> {
    verify_jar_magic(zip_bytes)?;
    let (content_dir, content_type) = content_target_for_software(software)?;

    let (stripped_prefix, extracted_entries) = {
        let mut archive = ZipArchive::new(Cursor::new(zip_bytes))
            .map_err(|e| AppError::BadRequest(format!("Invalid .zip archive: {e}")))?;

        let mut top_dirs = HashSet::new();
        let mut has_root_file = false;
        for i in 0..archive.len() {
            let entry = archive
                .by_index(i)
                .map_err(|e| AppError::BadRequest(format!("Failed reading zip entry: {e}")))?;
            let clean = entry.name().trim_start_matches('/').trim_end_matches('/');
            if clean.is_empty() {
                continue;
            }
            if let Some((first, _)) = clean.split_once('/') {
                top_dirs.insert(first.to_string());
            } else if !entry.is_dir() {
                has_root_file = true;
            } else {
                top_dirs.insert(clean.to_string());
            }
        }

        let common_prefix = if !has_root_file && top_dirs.len() == 1 {
            top_dirs.into_iter().next()
        } else {
            None
        };

        let mut files = Vec::new();
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| AppError::BadRequest(format!("Failed reading zip entry: {e}")))?;
            if entry.is_dir() {
                continue;
            }
            let raw_name = entry.name().trim_start_matches('/').to_string();
            let rel = if let Some(ref pfx) = common_prefix {
                raw_name
                    .strip_prefix(&format!("{pfx}/"))
                    .unwrap_or(&raw_name)
                    .to_string()
            } else {
                raw_name
            };
            if rel.is_empty() || rel.eq_ignore_ascii_case("eula.txt") {
                continue;
            }
            let _ = safe_join_relative(server_dir, &rel)?;
            let mut buf = Vec::new();
            entry
                .read_to_end(&mut buf)
                .map_err(|e| AppError::BadRequest(format!("Failed extracting '{rel}': {e}")))?;
            files.push((rel, buf));
        }
        (common_prefix, files)
    };

    tokio::fs::create_dir_all(server_dir)
        .await
        .map_err(|e| AppError::Internal(format!("failed creating server directory: {e}")))?;

    let mut files_extracted = 0usize;
    let mut mods_registered = 0usize;
    let jar_prefix = format!("{content_dir}/");

    for (rel, data) in extracted_entries {
        let dest = safe_join_relative(server_dir, &rel)?;
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| AppError::Internal(format!("failed creating parent dir: {e}")))?;
        }
        tokio::fs::write(&dest, &data)
            .await
            .map_err(|e| AppError::Internal(format!("failed writing '{rel}': {e}")))?;
        files_extracted += 1;

        if rel.starts_with(&jar_prefix)
            && rel.ends_with(".jar")
            && let Some(fname) = Path::new(&rel).file_name().and_then(|s| s.to_str())
            && let Ok(clean_name) = sanitize_filename(fname)
        {
            let display = clean_name.trim_end_matches(".jar").to_string();
            let _ = upsert_installed_row(
                pool,
                server_id,
                "serverpack",
                None,
                None,
                &display,
                &clean_name,
                content_type,
                true,
            )
            .await;
            mods_registered += 1;
        }
    }

    Ok(ServerPackExtractReport {
        files_extracted,
        mods_registered,
        stripped_prefix,
    })
}

async fn download_bytes(client: &Client, url: &str) -> AppResult<Vec<u8>> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Download request failed: {e}")))?
        .error_for_status()
        .map_err(|e| AppError::BadRequest(format!("Download returned HTTP error: {e}")))?;

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::Internal(format!("Failed reading download stream: {e}")))?;
    Ok(bytes.to_vec())
}

fn urlencoding_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_filenames_and_rejects_zip_slip() {
        assert!(sanitize_filename("spark-1.10.jar").is_ok());
        assert!(sanitize_filename("../evil.jar").is_err());
        assert!(sanitize_filename("sub/evil.jar").is_err());
        assert!(sanitize_filename(".hidden.jar").is_err());

        let base = Path::new("/tmp/server");
        assert!(safe_join_relative(base, "mods/lithium.jar").is_ok());
        assert!(safe_join_relative(base, "../../etc/passwd").is_err());
        assert!(safe_join_relative(base, "/etc/passwd").is_err());
        assert!(safe_join_relative(base, "mods/..\\evil.jar").is_err());
    }

    #[test]
    fn filters_client_only_mrpack_entries() {
        let client_only = MrpackFile {
            path: "mods/iris.jar".into(),
            downloads: vec![],
            env: Some(MrpackEnv {
                server: Some("unsupported".into()),
            }),
            hashes: None,
        };
        let both = MrpackFile {
            path: "mods/lithium.jar".into(),
            downloads: vec![],
            env: Some(MrpackEnv {
                server: Some("required".into()),
            }),
            hashes: None,
        };
        assert!(!should_install_mrpack_file(&client_only));
        assert!(should_install_mrpack_file(&both));
    }
}

export type Role = 'owner' | 'sub_admin' | 'sub_user';

export type GlobalPermission =
  | 'users.manage'
  | 'servers.create'
  | 'servers.delete'
  | 'settings.manage'
  | 'audit.view';

export type ServerPermission =
  | 'console.read'
  | 'console.write'
  | 'power.control'
  | 'files.read'
  | 'files.write'
  | 'sftp.access'
  | 'mods.manage'
  | 'backups.manage'
  | 'config.edit'
  | 'players.manage'
  | 'startup.edit';

export const ALL_GLOBAL_PERMISSIONS: { id: GlobalPermission; label: string; description: string }[] = [
  { id: 'users.manage', label: 'Manage Users', description: 'Create, edit, disable, and delete Sub-User accounts' },
  { id: 'servers.create', label: 'Create Servers', description: 'Provision new Minecraft servers' },
  { id: 'servers.delete', label: 'Delete Servers', description: 'Remove servers and stored world data' },
  { id: 'settings.manage', label: 'Panel Settings', description: 'Configure network addresses, session timeout, and integrations' },
  { id: 'audit.view', label: 'View Audit Logs', description: 'Inspect administrative and authentication history' },
];

export type ServerSoftware =
  | 'paper'
  | 'purpur'
  | 'fabric'
  | 'vanilla'
  | 'folia'
  | 'velocity'
  | 'quilt'
  | 'neoforge'
  | 'forge';

export type JvmPreset = 'aikar' | 'zgc' | 'minimal';

export type ContentSource = 'modrinth' | 'hangar' | 'spiget' | 'curseforge' | 'modpacks';

export interface UserProfile {
  id: string;
  username: string;
  email: string | null;
  role: Role;
  global_permissions: GlobalPermission[];
  totp_enabled: boolean;
}

export interface ManagedUser {
  id: string;
  username: string;
  email: string | null;
  role: Role;
  global_permissions: GlobalPermission[];
  totp_enabled: boolean;
  is_active: boolean;
  created_at: string;
}

export interface HealthResponse {
  status: string;
  initialized: boolean;
  version: string;
}

export interface DockerHealthInfo {
  connected: boolean;
  mode: string;
  version: string | null;
  api_version: string | null;
  os: string | null;
  architecture: string | null;
  containers_running: number;
  containers_total: number;
  error_message: string | null;
}

export interface HostTelemetry {
  detailed: boolean;
  cpu_usage_percent: number;
  memory_total_bytes: number;
  memory_used_bytes: number;
  memory_available_bytes: number;
  disk_total_bytes: number;
  disk_available_bytes: number;
  hostname?: string;
  os_name?: string;
  cpu_brand?: string;
  cpu_cores?: number;
  panel_rss_bytes?: number;
  host_uptime_seconds?: number;
  docker?: DockerHealthInfo;
}

export interface PublicNetworkEndpoints {
  public_panel_url: string;
  public_java_address: string;
  public_bedrock_address: string;
  session_idle_timeout_minutes: number;
  timezone: string;
}

export interface PanelSettingsView extends PublicNetworkEndpoints {
  overridden_java_server_count?: number;
  overridden_bedrock_server_count?: number;
  has_curseforge_api_key: boolean;
  has_discord_webhook: boolean;
  s3_endpoint: string;
  s3_bucket: string;
  s3_region: string;
  s3_access_key: string;
  has_s3_secret_key: boolean;
  s3_configured: boolean;
}

export interface ServerSummary {
  id: string;
  name: string;
  slug: string;
  software: ServerSoftware;
  mc_version: string;
  java_version: number;
  memory_mb: number;
  container_memory_mb: number;
  port: number;
  status: 'online' | 'starting' | 'sleeping' | 'stopped' | 'crashed';
  container_id: string | null;
  auto_sleep_enabled: boolean;
  auto_sleep_idle_minutes: number;
  sleep_motd: string;
  starting_motd: string;
  sleep_proxy_container_id: string | null;
  jvm_preset: JvmPreset;
  custom_jvm_args: string;
  docker_image: string;
  startup_jar: string;
  loader_version: string | null;
  last_exit_code: number | null;
  last_oom_killed: boolean;
  last_error: string | null;
  created_at: string;
  public_address: string | null;
  bedrock_enabled: boolean;
  bedrock_port: number;
  bedrock_public_address: string | null;
}

export interface ContainerRuntimeState {
  exists: boolean;
  running: boolean;
  status: string;
  exit_code: number | null;
  oom_killed: boolean;
  started_at: string | null;
}

export interface ContainerStatsSnapshot {
  cpu_percent: number;
  memory_usage_bytes: number;
  memory_limit_bytes: number;
  net_rx_bytes: number;
  net_tx_bytes: number;
}

export interface ServerDetailResponse {
  server: ServerSummary;
  runtime: ContainerRuntimeState;
  stats: ContainerStatsSnapshot;
  permissions: ServerPermission[];
}

export interface SoftwareCatalog {
  software: ServerSoftware;
  versions: { version: string; recommended_java: number; stable: boolean }[];
  note: string | null;
}

export interface InstalledContentItem {
  file_name: string;
  name: string;
  source: string;
  project_id: string | null;
  version_id: string | null;
  content_type: string;
  enabled: boolean;
  size_bytes: number;
  installed_at: string | null;
}

export interface ContentSearchResult {
  source: string;
  project_id: string;
  slug: string;
  name: string;
  description: string;
  author: string;
  downloads: number;
  icon_url: string | null;
  external_url: string | null;
  project_type: string;
}

export interface ContentSearchResponse {
  configured: boolean;
  results: ContentSearchResult[];
  message: string | null;
}

export interface InstallContentReport {
  installed: InstalledContentItem[];
  dependencies_installed: InstalledContentItem[];
  skipped_client_only: number;
  note: string | null;
}

export interface ServerPackExtractReport {
  files_extracted: number;
  mods_registered: number;
  stripped_prefix: string | null;
}

export interface FileEntryItem {
  name: string;
  path: string;
  is_dir: boolean;
  size_bytes: number;
  modified_at: string | null;
}

export interface ServerPropertiesData {
  exists: boolean;
  properties: Record<string, string>;
  raw?: string;
}

export interface PlayerOpEntry {
  uuid: string;
  name: string;
  level: number;
  bypassesPlayerLimit: boolean;
}

export interface PlayerWhitelistEntry {
  uuid: string;
  name: string;
}

export interface PlayerBanEntry {
  uuid: string;
  name: string;
  created: string;
  source: string;
  expires: string;
  reason: string;
}

export interface KnownPlayerEntry {
  uuid: string;
  name: string;
  expiresOn?: string;
}

export interface OnlinePlayerEntry {
  name: string;
  uuid: string | null;
}

export interface PlayersDirectoryResponse {
  online: boolean;
  whitelist_enabled: boolean;
  online_players: OnlinePlayerEntry[];
  offline_players: KnownPlayerEntry[];
  ops: PlayerOpEntry[];
  whitelist: PlayerWhitelistEntry[];
  banned: PlayerBanEntry[];
  known: KnownPlayerEntry[];
}

export type PlayerActionKind =
  | 'op'
  | 'deop'
  | 'whitelist_add'
  | 'whitelist_remove'
  | 'whitelist_on'
  | 'whitelist_off'
  | 'ban'
  | 'pardon'
  | 'kick';

export interface BackupRecordItem {
  id: string;
  server_id: string;
  name: string;
  file_name: string;
  storage_backend: string;
  s3_key: string | null;
  size_bytes: number;
  sha256: string;
  status: string;
  created_by: string | null;
  created_at: string;
}

export interface BackupScheduleItem {
  server_id: string;
  enabled: boolean;
  interval_minutes: number;
  retention_count: number;
  upload_to_s3: boolean;
  schedule_mode: 'daily' | 'interval';
  schedule_times: string[];
  timezone: string;
  last_run_at: string | null;
  next_run_at: string | null;
  last_error: string | null;
  updated_at: string;
}

export interface CrashDiagnosisItem {
  code: string;
  severity: string;
  title: string;
  summary: string;
  recommendation: string;
  evidence_line: string | null;
}

export interface CrashReportInfoItem {
  file_name: string;
  modified_at: string;
  size_bytes: number;
  excerpt: string;
}

export interface CrashAnalysisResult {
  server_id: string;
  container_status: string;
  exit_code: number | null;
  oom_killed: boolean;
  diagnoses: CrashDiagnosisItem[];
  crash_reports: CrashReportInfoItem[];
  latest_log_tail: string[];
  shareable_log_preview: string;
  analyzed_at: string;
}

export interface MclogsUploadResult {
  id: string;
  url: string;
  raw_url: string;
}

export interface WorldInfoView {
  level_name: string;
  seed: string;
  level_type: string;
  world_exists: boolean;
  nether_exists: boolean;
  end_exists: boolean;
  world_size_bytes: number;
}

export interface AuditLogEntry {
  id: number;
  actor_user_id: string | null;
  actor_username: string;
  action: string;
  target_type: string | null;
  target_id: string | null;
  metadata_json: string | null;
  ip_address: string | null;
  created_at: string;
}

export interface SessionEntry {
  id: string;
  ip_address: string | null;
  user_agent: string | null;
  expires_at: string;
  created_at: string;
  last_seen_at: string;
}

export class ApiError extends Error {
  status: number;
  code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

let unauthorizedHandler: ((reason?: string) => void) | null = null;

export function setUnauthorizedHandler(handler: ((reason?: string) => void) | null) {
  unauthorizedHandler = handler;
}

interface RequestOptions extends RequestInit {
  passive?: boolean;
}

async function request<T>(path: string, init: RequestOptions = {}): Promise<T> {
  const { passive, ...fetchInit } = init;
  const headers = new Headers(fetchInit.headers);
  if (passive) {
    headers.set('X-ObsidianDeck-Passive', '1');
  }
  if (fetchInit.method && fetchInit.method !== 'GET' && fetchInit.method !== 'HEAD') {
    headers.set('X-Requested-With', 'ObsidianDeck');
    if (fetchInit.body && !(fetchInit.body instanceof FormData) && !headers.has('Content-Type')) {
      headers.set('Content-Type', 'application/json');
    }
  }

  const res = await fetch(`/api/v1${path}`, {
    ...fetchInit,
    headers,
    credentials: 'include',
  });

  const text = await res.text();
  let data: Record<string, unknown> = {};
  if (text) {
    try {
      data = JSON.parse(text) as Record<string, unknown>;
    } catch {
      data = {};
    }
  }

  if (!res.ok) {
    const errObj = data?.error as { code?: string; message?: string } | undefined;
    const msg = errObj?.message ?? `Request failed (${res.status})`;
    if (
      res.status === 401 &&
      path !== '/auth/login' &&
      path !== '/auth/2fa/verify' &&
      path !== '/auth/me' &&
      unauthorizedHandler
    ) {
      unauthorizedHandler(msg);
    }
    throw new ApiError(res.status, errObj?.code ?? 'request_failed', msg);
  }

  return data as T;
}

async function uploadMultipart<T>(path: string, file: File): Promise<T> {
  const form = new FormData();
  form.append('file', file);
  return request<T>(path, { method: 'POST', body: form });
}

export const api = {
  health: () => request<HealthResponse>('/system/health'),
  login: (payload: { username: string; password: string }) =>
    request<{ requires_2fa: boolean; challenge_token?: string; user?: UserProfile }>('/auth/login', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  verifyTwoFa: (payload: { challenge_token: string; code: string }) =>
    request<{ requires_2fa: boolean; user: UserProfile }>('/auth/2fa/verify', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  logout: () => request<{ ok: boolean }>('/auth/logout', { method: 'POST' }),
  me: () => request<UserProfile>('/auth/me'),
  changePassword: (payload: { current_password: string; new_password: string }) =>
    request<{ ok: boolean }>('/auth/password', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  sessions: () => request<{ current_session_id: string; sessions: SessionEntry[] }>('/auth/sessions'),
  revokeSession: (id: string) => request<{ ok: boolean }>(`/auth/sessions/${id}`, { method: 'DELETE' }),
  enrollTwoFa: () =>
    request<{ secret: string; otpauth_url: string; qr_base64: string }>('/auth/2fa/enroll', {
      method: 'POST',
    }),
  confirmTwoFa: (code: string) =>
    request<{ enabled: boolean; recovery_codes: string[] }>('/auth/2fa/confirm', {
      method: 'POST',
      body: JSON.stringify({ code }),
    }),
  disableTwoFa: (password: string) =>
    request<{ enabled: boolean }>('/auth/2fa/disable', {
      method: 'POST',
      body: JSON.stringify({ password }),
    }),
  listUsers: () => request<{ users: ManagedUser[] }>('/users'),
  createUser: (payload: {
    username: string;
    email?: string;
    password: string;
    role: Role;
    global_permissions: GlobalPermission[];
  }) =>
    request<{ user: ManagedUser }>('/users', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  updateUser: (
    id: string,
    payload: {
      email?: string;
      password?: string;
      role?: Role;
      global_permissions?: GlobalPermission[];
      is_active?: boolean;
    },
  ) =>
    request<{ user: ManagedUser }>(`/users/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    }),
  deleteUser: (id: string) => request<{ ok: boolean }>(`/users/${id}`, { method: 'DELETE' }),
  assignServerPermissions: (userId: string, serverId: string, permissions: ServerPermission[]) =>
    request<{ user_id: string; server_id: string; permissions: ServerPermission[] }>(
      `/users/${userId}/servers/${serverId}`,
      {
        method: 'PUT',
        body: JSON.stringify({ permissions }),
      },
    ),
  serverCatalog: (software: ServerSoftware) =>
    request<{ catalog: SoftwareCatalog }>(`/servers/catalog/${software}`),
  listServers: (passive = false) =>
    request<{ servers: ServerSummary[] }>('/servers', { passive }),
  createServer: (payload: {
    name: string;
    software: ServerSoftware;
    mc_version: string;
    memory_mb: number;
    port: number;
    jvm_preset: JvmPreset;
    custom_jvm_args?: string;
    java_version?: number;
    public_address?: string;
    eula_accepted: boolean;
    start_after_create: boolean;
  }) =>
    request<{ server: ServerSummary }>('/servers', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getServer: (id: string, passive = false) =>
    request<ServerDetailResponse>(`/servers/${id}`, { passive }),
  renameServer: (id: string, name: string) =>
    request<{ server: ServerSummary }>(`/servers/${id}`, {
      method: 'PATCH',
      body: JSON.stringify({ name }),
    }),
  updateServerNetwork: (
    id: string,
    payload: {
      public_address?: string;
      bedrock_enabled: boolean;
      bedrock_port: number;
      bedrock_public_address?: string;
    },
  ) =>
    request<{ server: ServerSummary }>(`/servers/${id}/network`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    }),
  updateServerSleep: (
    id: string,
    payload: {
      auto_sleep_enabled: boolean;
      auto_sleep_idle_minutes: number;
      sleep_motd: string;
      starting_motd: string;
    },
  ) =>
    request<{ server: ServerSummary }>(`/servers/${id}/sleep`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    }),
  deleteServer: (id: string, deleteFiles: boolean) =>
    request<{ ok: boolean }>(`/servers/${id}?delete_files=${deleteFiles ? 'true' : 'false'}`, {
      method: 'DELETE',
    }),
  powerAction: (id: string, action: 'start' | 'stop' | 'restart' | 'kill' | 'sleep') =>
    request<{ server: ServerSummary }>(`/servers/${id}/power`, {
      method: 'POST',
      body: JSON.stringify({ action }),
    }),
  sendCommand: (id: string, command: string) =>
    request<{ ok: boolean }>(`/servers/${id}/command`, {
      method: 'POST',
      body: JSON.stringify({ command }),
    }),
  listContent: (serverId: string) =>
    request<{ directory: string; content_type: string; items: InstalledContentItem[] }>(
      `/servers/${serverId}/content`,
    ),
  searchContent: (serverId: string, source: ContentSource, query: string, offset = 0) =>
    request<ContentSearchResponse>(
      `/servers/${serverId}/content/search?source=${encodeURIComponent(source)}&q=${encodeURIComponent(query)}&offset=${offset}`,
    ),
  installContent: (
    serverId: string,
    payload: { source: ContentSource; project_id: string; name?: string },
  ) =>
    request<InstallContentReport>(`/servers/${serverId}/content/install`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  toggleContent: (serverId: string, fileName: string) =>
    request<{ file_name: string; enabled: boolean }>(`/servers/${serverId}/content/toggle`, {
      method: 'POST',
      body: JSON.stringify({ file_name: fileName }),
    }),
  deleteContent: (serverId: string, fileName: string) =>
    request<{ ok: boolean }>(
      `/servers/${serverId}/content/${encodeURIComponent(fileName)}`,
      { method: 'DELETE' },
    ),
  installGeyser: (serverId: string) =>
    request<{ report: InstallContentReport; bedrock_enabled: boolean; bedrock_port: number }>(
      `/servers/${serverId}/content/geyser`,
      { method: 'POST' },
    ),
  uploadContentJar: (serverId: string, file: File) =>
    uploadMultipart<{ item: InstalledContentItem }>(`/servers/${serverId}/content/upload`, file),
  uploadMrpack: (serverId: string, file: File) =>
    uploadMultipart<InstallContentReport>(`/servers/${serverId}/content/mrpack`, file),
  uploadServerPackZip: (serverId: string, file: File) =>
    uploadMultipart<{ report: ServerPackExtractReport }>(`/servers/${serverId}/content/serverpack`, file),
  installServerPackUrl: (serverId: string, url: string) =>
    request<{ report: ServerPackExtractReport }>(`/servers/${serverId}/content/serverpack-url`, {
      method: 'POST',
      body: JSON.stringify({ url }),
    }),
  listFiles: (serverId: string, path = '') =>
    request<{ path: string; entries: FileEntryItem[] }>(
      `/servers/${serverId}/files?path=${encodeURIComponent(path)}`,
    ),
  readFile: (serverId: string, path: string) =>
    request<{ path: string; content: string; size_bytes: number }>(
      `/servers/${serverId}/files/read?path=${encodeURIComponent(path)}`,
    ),
  writeFile: (serverId: string, path: string, content: string) =>
    request<{ path: string; size_bytes: number }>(`/servers/${serverId}/files/write`, {
      method: 'PUT',
      body: JSON.stringify({ path, content }),
    }),
  mkdir: (serverId: string, path: string) =>
    request<{ path: string }>(`/servers/${serverId}/files/mkdir`, {
      method: 'POST',
      body: JSON.stringify({ path }),
    }),
  renameFile: (serverId: string, from: string, to: string) =>
    request<{ from: string; to: string }>(`/servers/${serverId}/files/rename`, {
      method: 'POST',
      body: JSON.stringify({ from, to }),
    }),
  deleteFile: (serverId: string, path: string) =>
    request<{ ok: boolean }>(`/servers/${serverId}/files?path=${encodeURIComponent(path)}`, {
      method: 'DELETE',
    }),
  uploadFile: (serverId: string, path: string, file: File) =>
    uploadMultipart<{ path: string; size_bytes: number }>(
      `/servers/${serverId}/files/upload?path=${encodeURIComponent(path)}`,
      file,
    ),
  extractZip: (serverId: string, path: string, targetDir = '') =>
    request<{ extracted_files: number }>(`/servers/${serverId}/files/extract`, {
      method: 'POST',
      body: JSON.stringify({ path, target_dir: targetDir }),
    }),
  downloadFileUrl: (serverId: string, path: string) =>
    `/api/v1/servers/${serverId}/files/download?path=${encodeURIComponent(path)}`,
  getProperties: (serverId: string) =>
    request<ServerPropertiesData>(`/servers/${serverId}/properties`),
  updateProperties: (serverId: string, updates: Record<string, string>) =>
    request<ServerPropertiesData>(`/servers/${serverId}/properties`, {
      method: 'PUT',
      body: JSON.stringify({ updates }),
    }),
  getPlayers: (serverId: string) =>
    request<PlayersDirectoryResponse>(`/servers/${serverId}/players`),
  playerAction: (
    serverId: string,
    payload: { action: PlayerActionKind; username?: string; reason?: string },
  ) =>
    request<{ ok: boolean; dispatched_live: boolean; action: string; username: string }>(
      `/servers/${serverId}/players/action`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      },
    ),
  listBackups: (serverId: string) =>
    request<{
      backups: BackupRecordItem[];
      schedule: BackupScheduleItem;
      s3_configured: boolean;
    }>(`/servers/${serverId}/backups`),
  createBackup: (serverId: string, payload: { name?: string; upload_to_s3?: boolean }) =>
    request<{ backup: BackupRecordItem }>(`/servers/${serverId}/backups`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  updateBackupSchedule: (
    serverId: string,
    payload: {
      enabled: boolean;
      interval_minutes: number;
      retention_count: number;
      upload_to_s3: boolean;
      schedule_mode: 'daily' | 'interval';
      schedule_times: string[];
    },
  ) =>
    request<{ schedule: BackupScheduleItem }>(`/servers/${serverId}/backups/schedule`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  restoreBackup: (serverId: string, backupId: string) =>
    request<{ ok: boolean; backup: BackupRecordItem; message: string }>(
      `/servers/${serverId}/backups/${backupId}/restore`,
      { method: 'POST' },
    ),
  downloadBackupUrl: (serverId: string, backupId: string) =>
    `/api/v1/servers/${serverId}/backups/${backupId}/download`,
  deleteBackup: (serverId: string, backupId: string) =>
    request<{ ok: boolean }>(`/servers/${serverId}/backups/${backupId}`, {
      method: 'DELETE',
    }),
  analyzeCrash: (serverId: string) =>
    request<{ analysis: CrashAnalysisResult }>(`/servers/${serverId}/crash`),
  shareCrashToMclogs: (serverId: string, content?: string) =>
    request<{ upload: MclogsUploadResult }>(`/servers/${serverId}/crash/share`, {
      method: 'POST',
      body: JSON.stringify(content ? { content } : {}),
    }),
  getWorldInfo: (serverId: string) =>
    request<{ world: WorldInfoView }>(`/servers/${serverId}/world`),
  resetWorld: (
    serverId: string,
    payload: { seed: string; level_type?: string; create_backup_first: boolean },
  ) =>
    request<{ ok: boolean; level_name: string; seed: string; message: string }>(
      `/servers/${serverId}/world/reset`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      },
    ),
  uploadWorldZip: (serverId: string, file: File, backupFirst = true) =>
    uploadMultipart<{ ok: boolean; level_name: string; files_extracted: number; message: string }>(
      `/servers/${serverId}/world/upload?backup_first=${backupFirst ? 'true' : 'false'}`,
      file,
    ),
  hostTelemetry: (passive = false) =>
    request<{ host: HostTelemetry }>('/system/host', { passive }),
  auditLogs: (limit = 50) => request<{ logs: AuditLogEntry[] }>(`/system/audit?limit=${limit}`),
  publicEndpoints: () => request<{ endpoints: PublicNetworkEndpoints }>('/system/endpoints', { passive: true }),
  panelSettings: () => request<{ settings: PanelSettingsView }>('/system/settings'),
  updatePanelSettings: (payload: {
    public_panel_url: string;
    public_java_address: string;
    public_bedrock_address: string;
    session_idle_timeout_minutes: number;
    timezone?: string;
    clear_server_overrides?: boolean;
    curseforge_api_key?: string;
    discord_webhook_url?: string;
    s3_endpoint?: string;
    s3_bucket?: string;
    s3_region?: string;
    s3_access_key?: string;
    s3_secret_key?: string;
  }) =>
    request<{ settings: PanelSettingsView; endpoints: PublicNetworkEndpoints }>('/system/settings', {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  testDiscordAlert: (webhookUrl?: string) =>
    request<{ ok: boolean; message: string }>('/system/alerts/test', {
      method: 'POST',
      body: JSON.stringify(webhookUrl?.trim() ? { webhook_url: webhookUrl.trim() } : {}),
    }),
};

export function extractAddressHost(raw: string): string {
  const trimmed = raw.trim().replace(/^https?:\/\//i, '').split('/')[0] ?? '';
  if (!trimmed) return '';
  if (trimmed.startsWith('[')) {
    const closeIdx = trimmed.indexOf(']');
    if (closeIdx > 0) return trimmed.slice(0, closeIdx + 1);
  }
  const firstColon = trimmed.indexOf(':');
  const lastColon = trimmed.lastIndexOf(':');
  if (firstColon > 0 && firstColon === lastColon) {
    return trimmed.slice(0, firstColon).trim();
  }
  return trimmed;
}

export function resolveJavaAddress(
  server: Pick<ServerSummary, 'port' | 'public_address'>,
  endpoints?: PublicNetworkEndpoints | null,
): string {
  const custom = server.public_address?.trim();
  if (custom) return custom;
  const globalJava = endpoints?.public_java_address?.trim();
  if (globalJava) {
    if (server.port === 25565) return globalJava;
    const host = extractAddressHost(globalJava);
    if (host) return `${host}:${server.port}`;
  }
  return `${window.location.hostname || 'localhost'}:${server.port}`;
}

export function resolveBedrockAddress(
  server: Pick<ServerSummary, 'bedrock_port' | 'bedrock_public_address'>,
  endpoints?: PublicNetworkEndpoints | null,
): string {
  const custom = server.bedrock_public_address?.trim();
  if (custom) return custom;
  const globalBedrock = endpoints?.public_bedrock_address?.trim();
  if (globalBedrock) {
    if (server.bedrock_port === 19132) return globalBedrock;
    const host = extractAddressHost(globalBedrock);
    if (host) return `${host}:${server.bedrock_port}`;
  }
  return `${window.location.hostname || 'localhost'}:${server.bedrock_port}`;
}

export function serverWsUrl(serverId: string): string {
  const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  return `${proto}//${window.location.host}/api/v1/servers/${serverId}/ws`;
}

export function hasGlobalPerm(user: UserProfile, perm: GlobalPermission): boolean {
  return user.role === 'owner' || (user.role === 'sub_admin' && user.global_permissions.includes(perm));
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const exp = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / Math.pow(1024, exp);
  return `${value.toFixed(exp >= 2 ? 1 : 0)} ${units[exp]}`;
}

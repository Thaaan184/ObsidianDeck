export type Role = 'owner' | 'sub_admin' | 'sub_user';

export type GlobalPermission =
  | 'users.manage'
  | 'servers.create'
  | 'servers.delete'
  | 'settings.manage'
  | 'audit.view';

export const ALL_GLOBAL_PERMISSIONS: { id: GlobalPermission; label: string; description: string }[] = [
  { id: 'users.manage', label: 'Manage Users', description: 'Create, edit, disable, and delete Sub-User accounts' },
  { id: 'servers.create', label: 'Create Servers', description: 'Provision new Minecraft Docker containers' },
  { id: 'servers.delete', label: 'Delete Servers', description: 'Destroy containers and server data' },
  { id: 'settings.manage', label: 'Panel Settings', description: 'Configure global panel defaults and integrations' },
  { id: 'audit.view', label: 'View Audit Logs', description: 'Inspect administrative and authentication history' },
];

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
  hostname: string;
  os_name: string;
  cpu_brand: string;
  cpu_cores: number;
  cpu_usage_percent: number;
  memory_total_bytes: number;
  memory_used_bytes: number;
  memory_available_bytes: number;
  disk_total_bytes: number;
  disk_available_bytes: number;
  panel_rss_bytes: number;
  host_uptime_seconds: number;
  docker: DockerHealthInfo;
}

export interface ServerSummary {
  id: string;
  name: string;
  slug: string;
  software: string;
  mc_version: string;
  java_version: number;
  memory_mb: number;
  container_memory_mb: number;
  port: number;
  status: 'online' | 'starting' | 'sleeping' | 'stopped' | 'crashed';
  auto_sleep_enabled: boolean;
  created_at: string;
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

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  if (init.method && init.method !== 'GET' && init.method !== 'HEAD') {
    headers.set('X-Requested-With', 'ObsidianDeck');
    if (init.body && !headers.has('Content-Type')) {
      headers.set('Content-Type', 'application/json');
    }
  }

  const res = await fetch(`/api/v1${path}`, {
    ...init,
    headers,
    credentials: 'include',
  });

  const text = await res.text();
  const data = text ? JSON.parse(text) : {};

  if (!res.ok) {
    const errObj = data?.error;
    throw new ApiError(
      res.status,
      errObj?.code ?? 'request_failed',
      errObj?.message ?? `Request failed (${res.status})`,
    );
  }

  return data as T;
}

export const api = {
  health: () => request<HealthResponse>('/system/health'),
  setupOwner: (payload: { username: string; email?: string; password: string }) =>
    request<{ user: UserProfile }>('/auth/setup', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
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
  listServers: () => request<{ servers: ServerSummary[] }>('/servers'),
  hostTelemetry: () => request<{ host: HostTelemetry }>('/system/host'),
  auditLogs: (limit = 50) => request<{ logs: AuditLogEntry[] }>(`/system/audit?limit=${limit}`),
};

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

import { useCallback, useEffect, useState } from 'react';
import { RefreshCw } from 'lucide-react';
import { Button } from '../components/ui/Button';
import { EmptyState, ErrorState, LoadingSkeleton } from '../components/ui/StateViews';
import { StatusBadge } from '../components/ui/StatusBadge';
import {
  api,
  ApiError,
  formatBytes,
  hasGlobalPerm,
  type AuditLogEntry,
  type HostTelemetry,
  type UserProfile,
} from '../lib/api';

interface SystemPageProps {
  currentUser: UserProfile;
  onHostUpdate: (host: HostTelemetry) => void;
}

export function SystemPage({ currentUser, onHostUpdate }: SystemPageProps) {
  const [host, setHost] = useState<HostTelemetry | null>(null);
  const [logs, setLogs] = useState<AuditLogEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const canAudit = hasGlobalPerm(currentUser, 'audit.view');

  const loadSystem = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const hostRes = await api.hostTelemetry();
      setHost(hostRes.host);
      onHostUpdate(hostRes.host);

      if (canAudit) {
        const auditRes = await api.auditLogs(40);
        setLogs(auditRes.logs);
      }
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Unable to fetch system diagnostics.');
    } finally {
      setLoading(false);
    }
  }, [canAudit, onHostUpdate]);

  useEffect(() => {
    void loadSystem();
  }, [loadSystem]);

  const formatUptime = (secs: number) => {
    const days = Math.floor(secs / 86400);
    const hrs = Math.floor((secs % 86400) / 3600);
    const mins = Math.floor((secs % 3600) / 60);
    return `${days}d ${hrs}h ${mins}m`;
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-col gap-4 sm:flex-row sm:items-end sm:justify-between">
        <div>
          <h1 className="text-page-title text-[var(--text-primary)]">
            System & Diagnostics
          </h1>
          <p className="mt-1 text-[14px] text-[var(--text-muted)]">
            Live host hardware telemetry, Docker Engine health, and security audit history.
          </p>
        </div>
        <Button variant="secondary" size="sm" onClick={() => void loadSystem()} disabled={loading}>
          <RefreshCw size={14} aria-hidden="true" />
          <span>Refresh</span>
        </Button>
      </div>

      {loading ? (
        <LoadingSkeleton label="Reading host telemetry and Docker Engine status..." rows={4} />
      ) : error ? (
        <ErrorState title="Diagnostics unavailable" message={error} onRetry={() => void loadSystem()} />
      ) : host ? (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          <section className="surface-card p-5">
            <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">Host Hardware</h2>
            <dl className="mt-4 grid grid-cols-2 gap-y-3 text-[13px]">
              <dt className="text-[var(--text-muted)]">Hostname</dt>
              <dd className="font-mono-tabular text-right text-[var(--text-primary)]">{host.hostname}</dd>
              <dt className="text-[var(--text-muted)]">OS</dt>
              <dd className="text-right text-[var(--text-primary)]">{host.os_name}</dd>
              <dt className="text-[var(--text-muted)]">CPU</dt>
              <dd className="text-right text-[var(--text-primary)]">
                {host.cpu_brand} ({host.cpu_cores} cores)
              </dd>
              <dt className="text-[var(--text-muted)]">Memory</dt>
              <dd className="font-mono-tabular text-right text-[var(--text-primary)]">
                {formatBytes(host.memory_used_bytes)} / {formatBytes(host.memory_total_bytes)}
              </dd>
              <dt className="text-[var(--text-muted)]">Data Volume</dt>
              <dd className="font-mono-tabular text-right text-[var(--text-primary)]">
                {formatBytes(host.disk_available_bytes)} free of {formatBytes(host.disk_total_bytes)}
              </dd>
              <dt className="text-[var(--text-muted)]">Panel RSS</dt>
              <dd className="font-mono-tabular text-right text-[var(--accent-text)]">
                {formatBytes(host.panel_rss_bytes)}
              </dd>
              <dt className="text-[var(--text-muted)]">Host Uptime</dt>
              <dd className="font-mono-tabular text-right text-[var(--text-primary)]">
                {formatUptime(host.host_uptime_seconds)}
              </dd>
            </dl>
          </section>

          <section className="surface-card p-5">
            <div className="flex items-center justify-between">
              <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">Docker Engine</h2>
              <StatusBadge
                tone={host.docker.connected ? 'ok' : 'danger'}
                label={host.docker.connected ? 'Connected' : 'Disconnected'}
              />
            </div>
            <dl className="mt-4 grid grid-cols-2 gap-y-3 text-[13px]">
              <dt className="text-[var(--text-muted)]">Runtime Mode</dt>
              <dd className="font-mono-tabular text-right text-[var(--text-primary)]">{host.docker.mode}</dd>
              <dt className="text-[var(--text-muted)]">Engine Version</dt>
              <dd className="font-mono-tabular text-right text-[var(--text-primary)]">
                {host.docker.version ?? 'Unavailable'}
              </dd>
              <dt className="text-[var(--text-muted)]">API Version</dt>
              <dd className="font-mono-tabular text-right text-[var(--text-primary)]">
                {host.docker.api_version ?? 'Unavailable'}
              </dd>
              <dt className="text-[var(--text-muted)]">Platform</dt>
              <dd className="font-mono-tabular text-right text-[var(--text-primary)]">
                {host.docker.os ?? 'Unknown'} ({host.docker.architecture ?? '?'})
              </dd>
              <dt className="text-[var(--text-muted)]">Containers</dt>
              <dd className="font-mono-tabular text-right text-[var(--text-primary)]">
                {host.docker.containers_running} running / {host.docker.containers_total} total
              </dd>
            </dl>
            {host.docker.error_message && (
              <p className="mt-3 rounded-[8px] bg-[var(--danger-tint)] px-3 py-2 text-[12px] text-[var(--danger-text)]">
                {host.docker.error_message}
              </p>
            )}
          </section>
        </div>
      ) : null}

      {canAudit && (
        <section className="space-y-3">
          <h2 className="text-[17px] font-semibold text-[var(--text-primary)]">Recent Audit Log</h2>
          {logs.length === 0 ? (
            <EmptyState
              title="No audit events yet"
              description="Authentication, user management, and server lifecycle events appear here automatically."
            />
          ) : (
            <>
              <div className="space-y-2.5 md:hidden">
                {logs.map((entry) => (
                  <article key={entry.id} className="surface-card space-y-1.5 p-3.5 text-[12.5px]">
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-mono-tabular font-medium text-[var(--accent-text)] break-all">
                        {entry.action}
                      </span>
                      <span className="shrink-0 font-semibold text-[var(--text-primary)]">
                        {entry.actor_username}
                      </span>
                    </div>
                    <div className="flex items-center justify-between gap-2 text-[11.5px] text-[var(--text-muted)]">
                      <span className="font-mono-tabular">
                        {new Date(entry.created_at).toLocaleString()}
                      </span>
                      <span className="font-mono-tabular">{entry.ip_address ?? 'Direct'}</span>
                    </div>
                  </article>
                ))}
              </div>

              <div className="surface-card hidden max-w-full overflow-hidden md:block">
                <div className="overflow-x-auto">
                  <table className="w-full min-w-[640px] border-collapse text-left text-[13px]">
                    <thead>
                      <tr className="bg-[var(--bg-elevated)] text-[12px] font-semibold text-[var(--text-muted)] shadow-[inset_0_-1px_0_0_var(--ring-subtle)]">
                        <th className="px-4 py-2.5">Timestamp</th>
                        <th className="px-4 py-2.5">Actor</th>
                        <th className="px-4 py-2.5">Action</th>
                        <th className="px-4 py-2.5">Source IP</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-[var(--ring-subtle)]">
                      {logs.map((entry) => (
                        <tr key={entry.id}>
                          <td className="font-mono-tabular px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                            {new Date(entry.created_at).toLocaleString()}
                          </td>
                          <td className="px-4 py-2.5 font-medium text-[var(--text-primary)]">
                            {entry.actor_username}
                          </td>
                          <td className="font-mono-tabular px-4 py-2.5 text-[12px] text-[var(--accent-text)]">
                            {entry.action}
                          </td>
                          <td className="font-mono-tabular px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                            {entry.ip_address ?? 'Direct'}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            </>
          )}
        </section>
      )}
    </div>
  );
}

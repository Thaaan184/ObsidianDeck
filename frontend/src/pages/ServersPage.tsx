import { useCallback, useEffect, useState } from 'react';
import { RefreshCw } from 'lucide-react';
import { Button } from '../components/ui/Button';
import { SegmentedTabs } from '../components/ui/SegmentedTabs';
import { EmptyState, ErrorState, LoadingSkeleton } from '../components/ui/StateViews';
import { StatusBadge, type BadgeTone } from '../components/ui/StatusBadge';
import { api, ApiError, formatBytes, type HostTelemetry, type ServerSummary } from '../lib/api';

type ServerFilter = 'all' | 'online' | 'sleeping' | 'stopped';

interface ServersPageProps {
  onHostUpdate: (host: HostTelemetry) => void;
}

export function ServersPage({ onHostUpdate }: ServersPageProps) {
  const [filter, setFilter] = useState<ServerFilter>('all');
  const [servers, setServers] = useState<ServerSummary[]>([]);
  const [host, setHost] = useState<HostTelemetry | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const loadData = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [srvRes, hostRes] = await Promise.all([api.listServers(), api.hostTelemetry()]);
      setServers(srvRes.servers);
      setHost(hostRes.host);
      onHostUpdate(hostRes.host);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Unable to load server inventory.');
    } finally {
      setLoading(false);
    }
  }, [onHostUpdate]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  const counts = {
    all: servers.length,
    online: servers.filter((s) => s.status === 'online' || s.status === 'starting').length,
    sleeping: servers.filter((s) => s.status === 'sleeping').length,
    stopped: servers.filter((s) => s.status === 'stopped' || s.status === 'crashed').length,
  };

  const filtered = servers.filter((s) => {
    if (filter === 'all') return true;
    if (filter === 'online') return s.status === 'online' || s.status === 'starting';
    if (filter === 'sleeping') return s.status === 'sleeping';
    return s.status === 'stopped' || s.status === 'crashed';
  });

  const badgeForStatus = (status: ServerSummary['status']): { tone: BadgeTone; label: string } => {
    switch (status) {
      case 'online':
        return { tone: 'ok', label: 'Online' };
      case 'starting':
        return { tone: 'warn', label: 'Starting' };
      case 'sleeping':
        return { tone: 'warn', label: 'Sleeping' };
      case 'crashed':
        return { tone: 'danger', label: 'Crashed' };
      default:
        return { tone: 'neutral', label: 'Stopped' };
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-col gap-4 sm:flex-row sm:items-end sm:justify-between">
        <div>
          <h1 className="text-[24px] font-bold tracking-[-0.025em] text-[var(--text-primary)]">
            Minecraft Servers
          </h1>
          <p className="mt-1 text-[14px] text-[var(--text-muted)]">
            Manage isolated Java Edition instances running on this Docker host.
          </p>
        </div>
        <Button variant="secondary" size="sm" onClick={() => void loadData()} disabled={loading}>
          <RefreshCw size={14} aria-hidden="true" />
          <span>Refresh</span>
        </Button>
      </div>

      {host && (
        <section aria-label="Host capacity summary" className="surface-card p-4 sm:p-5">
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
            <div>
              <p className="text-[12px] font-medium text-[var(--text-muted)]">Host CPU</p>
              <p className="font-mono-tabular mt-1 text-[16px] font-semibold text-[var(--text-primary)]">
                {host.cpu_cores} cores ({host.cpu_usage_percent.toFixed(1)}%)
              </p>
            </div>
            <div>
              <p className="text-[12px] font-medium text-[var(--text-muted)]">Host RAM Available</p>
              <p className="font-mono-tabular mt-1 text-[16px] font-semibold text-[var(--text-primary)]">
                {formatBytes(host.memory_available_bytes)} / {formatBytes(host.memory_total_bytes)}
              </p>
            </div>
            <div>
              <p className="text-[12px] font-medium text-[var(--text-muted)]">Storage Free</p>
              <p className="font-mono-tabular mt-1 text-[16px] font-semibold text-[var(--text-primary)]">
                {formatBytes(host.disk_available_bytes)} / {formatBytes(host.disk_total_bytes)}
              </p>
            </div>
            <div>
              <p className="text-[12px] font-medium text-[var(--text-muted)]">Panel Memory</p>
              <p className="font-mono-tabular mt-1 text-[16px] font-semibold text-[var(--text-primary)]">
                {formatBytes(host.panel_rss_bytes)}
              </p>
            </div>
          </div>
        </section>
      )}

      <div className="flex flex-wrap items-center justify-between gap-3">
        <SegmentedTabs
          ariaLabel="Filter servers by state"
          value={filter}
          onChange={setFilter}
          items={[
            { id: 'all', label: 'All', count: counts.all },
            { id: 'online', label: 'Online', count: counts.online },
            { id: 'sleeping', label: 'Sleeping', count: counts.sleeping },
            { id: 'stopped', label: 'Stopped', count: counts.stopped },
          ]}
        />
      </div>

      {loading ? (
        <LoadingSkeleton label="Loading Minecraft instances and host telemetry..." rows={3} />
      ) : error ? (
        <ErrorState title="Could not load servers" message={error} onRetry={() => void loadData()} />
      ) : filtered.length === 0 ? (
        <EmptyState
          title={servers.length === 0 ? 'No Minecraft servers provisioned yet' : 'No servers match this filter'}
          description={
            servers.length === 0
              ? 'Foundation Milestone 1 is active: authentication, RBAC, host diagnostics, and Docker Engine connectivity are verified. Server container creation arrives in Milestone 2.'
              : 'Select "All" above to view all configured instances.'
          }
          action={
            servers.length > 0 ? (
              <Button variant="secondary" size="sm" onClick={() => setFilter('all')}>
                Show all servers
              </Button>
            ) : undefined
          }
        />
      ) : (
        <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
          {filtered.map((srv) => {
            const badge = badgeForStatus(srv.status);
            return (
              <article key={srv.id} className="surface-card-interactive p-5">
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0">
                    <h2 className="truncate text-[16px] font-semibold text-[var(--text-primary)]">
                      {srv.name}
                    </h2>
                    <p className="font-mono-tabular mt-1 text-[12px] text-[var(--text-muted)]">
                      {srv.software} {srv.mc_version} · Java {srv.java_version} · Port {srv.port}
                    </p>
                  </div>
                  <StatusBadge tone={badge.tone} label={badge.label} />
                </div>
                <div className="mt-4 flex items-center justify-between border-t border-[var(--ring-subtle)] pt-3 text-[12px] text-[var(--text-muted)]">
                  <span className="font-mono-tabular">
                    JVM {srv.memory_mb} MB (Container {srv.container_memory_mb} MB)
                  </span>
                  <span>{srv.auto_sleep_enabled ? 'Auto-sleep on' : 'Always on'}</span>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}

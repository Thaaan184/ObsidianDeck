import { useCallback, useEffect, useState } from 'react';
import { AlertTriangle, ArrowRight, Plus, RefreshCw } from 'lucide-react';
import { CreateServerDialog } from '../components/CreateServerDialog';
import { Button } from '../components/ui/Button';
import { CopyButton } from '../components/ui/CopyButton';
import { SegmentedTabs } from '../components/ui/SegmentedTabs';
import { EmptyState, ErrorState, LoadingSkeleton } from '../components/ui/StateViews';
import { StatusBadge, type BadgeTone } from '../components/ui/StatusBadge';
import {
  api,
  ApiError,
  formatBytes,
  hasGlobalPerm,
  resolveBedrockAddress,
  resolveJavaAddress,
  type HostTelemetry,
  type PublicNetworkEndpoints,
  type ServerSummary,
  type UserProfile,
} from '../lib/api';

type ServerFilter = 'all' | 'online' | 'sleeping' | 'stopped';

interface ServersPageProps {
  currentUser: UserProfile;
  networkEndpoints: PublicNetworkEndpoints | null;
  onHostUpdate: (host: HostTelemetry) => void;
  onServersUpdate: (servers: ServerSummary[]) => void;
  onOpenServer: (serverId: string) => void;
}

export function ServersPage({
  currentUser,
  networkEndpoints,
  onHostUpdate,
  onServersUpdate,
  onOpenServer,
}: ServersPageProps) {
  const [filter, setFilter] = useState<ServerFilter>('all');
  const [servers, setServers] = useState<ServerSummary[]>([]);
  const [host, setHost] = useState<HostTelemetry | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [createOpen, setCreateOpen] = useState(false);

  const canCreate = hasGlobalPerm(currentUser, 'servers.create');

  const loadData = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [srvRes, hostRes] = await Promise.all([api.listServers(), api.hostTelemetry()]);
      setServers(srvRes.servers);
      setHost(hostRes.host);
      onServersUpdate(srvRes.servers);
      onHostUpdate(hostRes.host);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Unable to load server inventory.');
    } finally {
      setLoading(false);
    }
  }, [onHostUpdate, onServersUpdate]);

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

  const diskUsedBytes = host ? Math.max(0, host.disk_total_bytes - host.disk_available_bytes) : 0;

  return (
    <div className="space-y-6">
      <div className="flex flex-col gap-4 sm:flex-row sm:items-end sm:justify-between">
        <div>
          <h1 className="text-page-title text-[var(--text-primary)]">
            Minecraft Servers
          </h1>
          <p className="mt-1 text-[14px] text-[var(--text-muted)]">
            Create, configure, and monitor your Minecraft Java Edition worlds.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button variant="secondary" size="sm" onClick={() => void loadData()} disabled={loading}>
            <RefreshCw size={14} aria-hidden="true" />
            <span>Refresh</span>
          </Button>
          {canCreate && (
            <Button variant="primary" size="sm" onClick={() => setCreateOpen(true)}>
              <Plus size={15} aria-hidden="true" />
              <span>New server</span>
            </Button>
          )}
        </div>
      </div>

      {host && (
        <section aria-label="Resource usage summary" className="surface-card p-4 sm:p-5">
          {host.detailed ? (
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
              <div>
                <p className="text-micro-label">CPU Usage</p>
                <p className="text-metric-lg mt-1 text-[var(--text-primary)]">
                  {host.cpu_cores ?? 0} cores ({host.cpu_usage_percent.toFixed(1)}%)
                </p>
              </div>
              <div>
                <p className="text-micro-label">RAM Usage</p>
                <p className="text-metric-lg mt-1 text-[var(--text-primary)]">
                  {formatBytes(host.memory_used_bytes)} / {formatBytes(host.memory_total_bytes)}
                </p>
              </div>
              <div>
                <p className="text-micro-label">Storage Free</p>
                <p className="text-metric-lg mt-1 text-[var(--text-primary)]">
                  {formatBytes(host.disk_available_bytes)} / {formatBytes(host.disk_total_bytes)}
                </p>
              </div>
              <div>
                <p className="text-micro-label">Panel Memory</p>
                <p className="text-metric-lg mt-1 text-[var(--accent-text)]">
                  {formatBytes(host.panel_rss_bytes ?? 0)}
                </p>
              </div>
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
              <div>
                <p className="text-micro-label">CPU Usage</p>
                <p className="text-metric-lg mt-1 text-[var(--text-primary)]">
                  {host.cpu_usage_percent.toFixed(1)}%
                </p>
              </div>
              <div>
                <p className="text-micro-label">RAM Usage</p>
                <p className="text-metric-lg mt-1 text-[var(--text-primary)]">
                  {formatBytes(host.memory_used_bytes)} / {formatBytes(host.memory_total_bytes)}
                </p>
              </div>
              <div>
                <p className="text-micro-label">Storage Usage</p>
                <p className="text-metric-lg mt-1 text-[var(--text-primary)]">
                  {formatBytes(diskUsedBytes)} / {formatBytes(host.disk_total_bytes)}
                </p>
              </div>
            </div>
          )}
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
        <LoadingSkeleton label="Loading Minecraft servers and usage metrics..." rows={3} />
      ) : error ? (
        <ErrorState title="Could not load servers" message={error} onRetry={() => void loadData()} />
      ) : filtered.length === 0 ? (
        <EmptyState
          title={servers.length === 0 ? 'No Minecraft servers yet' : 'No servers match this filter'}
          description={
            servers.length === 0
              ? 'Create your first Paper, Purpur, Fabric, Vanilla, or Velocity server. ObsidianDeck automatically picks the right Java runtime and reserves safe memory headroom.'
              : 'Select "All" above to view all configured servers.'
          }
          action={
            servers.length === 0 && canCreate ? (
              <Button variant="primary" onClick={() => setCreateOpen(true)}>
                <Plus size={16} aria-hidden="true" />
                <span>Create first server</span>
              </Button>
            ) : servers.length > 0 ? (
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
            const javaAddress = resolveJavaAddress(srv, networkEndpoints);
            const bedrockAddress = srv.bedrock_enabled
              ? resolveBedrockAddress(srv, networkEndpoints)
              : null;

            return (
              <article key={srv.id} className="surface-card-interactive group flex flex-col justify-between p-5">
                <div>
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0">
                      <h2 className="truncate text-[16px] font-[650] tracking-[-0.015em] text-[var(--text-primary)]">
                        {srv.name}
                      </h2>
                      <p className="font-mono-tabular mt-1 text-[12px] text-[var(--text-muted)]">
                        {srv.software} {srv.mc_version} · Java {srv.java_version} · {srv.jvm_preset.toUpperCase()}
                        {srv.auto_sleep_enabled ? ` · Auto-Sleep ${srv.auto_sleep_idle_minutes}m` : ''}
                      </p>
                    </div>
                    <StatusBadge tone={badge.tone} label={badge.label} />
                  </div>

                  {bedrockAddress && (
                    <p className="font-mono-tabular mt-2.5 text-[11.5px] text-[var(--accent-text)]">
                      Bedrock: {bedrockAddress}
                    </p>
                  )}

                  {srv.last_oom_killed && (
                    <div className="mt-3 flex items-center gap-2 rounded-[8px] bg-[var(--danger-tint)] px-3 py-1.5 text-[12px] font-medium text-[var(--danger-text)]">
                      <AlertTriangle size={13} aria-hidden="true" />
                      <span>Last exit exceeded allocated memory</span>
                    </div>
                  )}
                </div>

                <div className="mt-5 flex flex-wrap items-center justify-between gap-3 border-t border-[var(--ring-subtle)] pt-3.5">
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="font-mono-tabular truncate text-[12px] text-[var(--text-muted)]">
                      {javaAddress}
                    </span>
                    <CopyButton value={javaAddress} label="Copy address" compact />
                  </div>

                  <div className="flex items-center gap-3">
                    <span className="font-mono-tabular text-[12px] text-[var(--text-muted)]">
                      {srv.memory_mb} MB
                    </span>
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() => onOpenServer(srv.id)}
                      className="group/btn"
                    >
                      <span>Open</span>
                      <ArrowRight
                        size={14}
                        aria-hidden="true"
                        className="transition-transform duration-150 group-hover/btn:translate-x-0.5"
                      />
                    </Button>
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}

      <CreateServerDialog
        open={createOpen}
        existingPorts={servers.map((s) => s.port)}
        networkEndpoints={networkEndpoints}
        onClose={() => setCreateOpen(false)}
        onCreated={(srv) => {
          setCreateOpen(false);
          onOpenServer(srv.id);
        }}
      />
    </div>
  );
}

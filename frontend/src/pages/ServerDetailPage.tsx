import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import {
  AlertTriangle,
  ArrowDown,
  ArrowLeft,
  Moon,
  Pencil,
  Play,
  RotateCw,
  Send,
  Skull,
  Square,
  Trash2,
} from 'lucide-react';
import { ServerBackupsPanel } from '../components/ServerBackupsPanel';
import { ServerContentHub } from '../components/ServerContentHub';
import { ServerCrashPanel } from '../components/ServerCrashPanel';
import { ServerFileManager } from '../components/ServerFileManager';
import { ServerPlayersManager } from '../components/ServerPlayersManager';
import { ServerPropertiesEditor } from '../components/ServerPropertiesEditor';
import { ServerSleepPanel } from '../components/ServerSleepPanel';
import { ServerWorldPanel } from '../components/ServerWorldPanel';
import { Button } from '../components/ui/Button';
import { CopyButton } from '../components/ui/CopyButton';
import { Dialog } from '../components/ui/Dialog';
import { FormField } from '../components/ui/FormField';
import { SegmentedTabs } from '../components/ui/SegmentedTabs';
import { ErrorState, LoadingSkeleton } from '../components/ui/StateViews';
import { StatusBadge, type BadgeTone } from '../components/ui/StatusBadge';
import { lineLogLevel, parseAnsiLine } from '../lib/ansi';
import { DEFAULT_TIMEZONE, formatTimezoneBadge } from '../lib/time';
import {
  api,
  ApiError,
  formatBytes,
  hasGlobalPerm,
  resolveBedrockAddress,
  resolveJavaAddress,
  serverWsUrl,
  type ContainerStatsSnapshot,
  type PublicNetworkEndpoints,
  type ServerPermission,
  type ServerSummary,
  type UserProfile,
} from '../lib/api';

interface ServerDetailPageProps {
  serverId: string;
  currentUser: UserProfile;
  networkEndpoints: PublicNetworkEndpoints | null;
  onBack: () => void;
  onTitleChange: (name: string | null) => void;
  onDeleted: () => void;
}

type WorkspaceTab =
  | 'console'
  | 'content'
  | 'files'
  | 'properties'
  | 'world'
  | 'players'
  | 'backups'
  | 'sleep'
  | 'crash'
  | 'network';
type LogFilter = 'all' | 'warn' | 'error';

const MAX_LOG_LINES = 2000;

export function ServerDetailPage({
  serverId,
  currentUser,
  networkEndpoints,
  onBack,
  onTitleChange,
  onDeleted,
}: ServerDetailPageProps) {
  const [server, setServer] = useState<ServerSummary | null>(null);
  const [stats, setStats] = useState<ContainerStatsSnapshot>({
    cpu_percent: 0,
    memory_usage_bytes: 0,
    memory_limit_bytes: 0,
    net_rx_bytes: 0,
    net_tx_bytes: 0,
  });
  const [perms, setPerms] = useState<ServerPermission[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [workspaceTab, setWorkspaceTab] = useState<WorkspaceTab>('console');

  const [powerBusy, setPowerBusy] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [killConfirmOpen, setKillConfirmOpen] = useState(false);
  const [deleteConfirmOpen, setDeleteConfirmOpen] = useState(false);
  const [deleteFiles, setDeleteFiles] = useState(true);
  const [deleting, setDeleting] = useState(false);
  const [renameOpen, setRenameOpen] = useState(false);
  const [renameInput, setRenameInput] = useState('');
  const [renaming, setRenaming] = useState(false);
  const [renameError, setRenameError] = useState<string | null>(null);

  const [netJavaAddr, setNetJavaAddr] = useState('');
  const [netBedrockEnabled, setNetBedrockEnabled] = useState(false);
  const [netBedrockPort, setNetBedrockPort] = useState(19132);
  const [netBedrockAddr, setNetBedrockAddr] = useState('');
  const [netSaving, setNetSaving] = useState(false);
  const [netStatusMsg, setNetStatusMsg] = useState<string | null>(null);

  const [wsConnected, setWsConnected] = useState(false);
  const [lines, setLines] = useState<string[]>([]);
  const [logFilter, setLogFilter] = useState<LogFilter>('all');
  const [logQuery, setLogQuery] = useState('');
  const [autoScroll, setAutoScroll] = useState(true);
  const [commandInput, setCommandInput] = useState('');
  const [history, setHistory] = useState<string[]>([]);
  const [historyIdx, setHistoryIdx] = useState(-1);

  const logContainerRef = useRef<HTMLDivElement>(null);
  const wsRef = useRef<WebSocket | null>(null);

  const loadDetail = useCallback(
    async (silent = false) => {
      if (!silent) {
        setLoading(true);
        setError(null);
      }
      try {
        const res = await api.getServer(serverId, silent);
        setServer(res.server);
        setStats(res.stats);
        setPerms(res.permissions);
        setNetJavaAddr(res.server.public_address ?? '');
        setNetBedrockEnabled(res.server.bedrock_enabled);
        setNetBedrockPort(res.server.bedrock_port);
        setNetBedrockAddr(res.server.bedrock_public_address ?? '');
        onTitleChange(res.server.name);
      } catch (err) {
        if (!silent) {
          setError(err instanceof ApiError ? err.message : 'Unable to load server workspace.');
        }
      } finally {
        if (!silent) setLoading(false);
      }
    },
    [onTitleChange, serverId],
  );

  useEffect(() => {
    void loadDetail(false);
    return () => onTitleChange(null);
  }, [loadDetail, onTitleChange]);

  const panelTimezone = networkEndpoints?.timezone || DEFAULT_TIMEZONE;

  useEffect(() => {
    let active = true;
    let reconnectTimer: number | undefined;

    const connect = () => {
      if (!active) return;
      const ws = new WebSocket(serverWsUrl(serverId));
      wsRef.current = ws;

      ws.onopen = () => {
        if (active) setWsConnected(true);
      };

      ws.onmessage = (event) => {
        if (!active) return;
        try {
          const msg = JSON.parse(event.data);
          if (msg.type === 'log' && typeof msg.line === 'string') {
            setLines((prev) => {
              const next = [...prev, msg.line as string];
              return next.length > MAX_LOG_LINES ? next.slice(next.length - MAX_LOG_LINES) : next;
            });
          } else if (msg.type === 'telemetry') {
            if (msg.stats) setStats(msg.stats as ContainerStatsSnapshot);
            setServer((prev) =>
              prev
                ? {
                    ...prev,
                    status: msg.status ?? prev.status,
                    last_oom_killed: Boolean(msg.oom_killed),
                    last_exit_code:
                      typeof msg.exit_code === 'number' ? msg.exit_code : prev.last_exit_code,
                  }
                : prev,
            );
          }
        } catch {
          // Ignore malformed WS frame
        }
      };

      ws.onclose = () => {
        if (!active) return;
        setWsConnected(false);
        reconnectTimer = window.setTimeout(connect, 2500);
      };
    };

    connect();
    return () => {
      active = false;
      if (reconnectTimer) window.clearTimeout(reconnectTimer);
      wsRef.current?.close();
    };
  }, [panelTimezone, serverId]);

  useEffect(() => {
    if (!autoScroll) return;
    const el = logContainerRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  }, [autoScroll, lines, workspaceTab]);

  const handleLogScroll = () => {
    const el = logContainerRef.current;
    if (!el) return;
    const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 36;
    if (atBottom !== autoScroll) {
      setAutoScroll(atBottom);
    }
  };

  const filteredLines = useMemo(() => {
    const q = logQuery.trim().toLowerCase();
    return lines.filter((line) => {
      if (logFilter === 'warn' && lineLogLevel(line) !== 'warn') return false;
      if (logFilter === 'error' && lineLogLevel(line) !== 'error') return false;
      if (q && !line.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [lines, logFilter, logQuery]);

  const canPower = perms.includes('power.control');
  const canWriteConsole = perms.includes('console.write');
  const canManageMods = perms.includes('mods.manage');
  const canReadFiles = perms.includes('files.read') || perms.includes('files.write');
  const canWriteFiles = perms.includes('files.write');
  const canEditConfig = perms.includes('config.edit');
  const canManagePlayers = perms.includes('players.manage');
  const canManageBackups = perms.includes('backups.manage');
  const canEditNetwork = perms.includes('config.edit') || perms.includes('startup.edit');
  const canDelete = hasGlobalPerm(currentUser, 'servers.delete');
  const isOwner = currentUser.role === 'owner';

  const triggerPower = async (action: 'start' | 'stop' | 'restart' | 'kill' | 'sleep') => {
    setActionError(null);
    setPowerBusy(action);
    try {
      if (action === 'start' || action === 'restart') {
        setLines([]);
      }
      const res = await api.powerAction(serverId, action);
      setServer(res.server);
    } catch (err) {
      setActionError(err instanceof ApiError ? err.message : `Power action '${action}' failed.`);
    } finally {
      setPowerBusy(null);
    }
  };

  const handleSendCommand = async (e: FormEvent) => {
    e.preventDefault();
    const cmd = commandInput.trim();
    if (!cmd || !canWriteConsole) return;
    setActionError(null);
    setHistory((prev) => [cmd, ...prev.slice(0, 49)]);
    setHistoryIdx(-1);
    setCommandInput('');

    if (wsRef.current && wsRef.current.readyState === WebSocket.OPEN) {
      wsRef.current.send(JSON.stringify({ type: 'command', command: cmd }));
    } else {
      try {
        await api.sendCommand(serverId, cmd);
      } catch (err) {
        setActionError(err instanceof ApiError ? err.message : 'Unable to send command.');
      }
    }
  };

  const handleDelete = async () => {
    setDeleting(true);
    setActionError(null);
    try {
      await api.deleteServer(serverId, deleteFiles);
      setDeleteConfirmOpen(false);
      onDeleted();
    } catch (err) {
      setActionError(err instanceof ApiError ? err.message : 'Failed to delete server.');
    } finally {
      setDeleting(false);
    }
  };

  const handleSaveNetwork = async (e: FormEvent) => {
    e.preventDefault();
    setNetSaving(true);
    setNetStatusMsg(null);
    setActionError(null);
    const bedrockPortOrToggleChanged = server
      ? server.bedrock_enabled !== netBedrockEnabled || server.bedrock_port !== netBedrockPort
      : true;
    try {
      const res = await api.updateServerNetwork(serverId, {
        public_address: netJavaAddr.trim(),
        bedrock_enabled: netBedrockEnabled,
        bedrock_port: netBedrockPort,
        bedrock_public_address: netBedrockAddr.trim(),
      });
      setServer(res.server);
      setNetJavaAddr(res.server.public_address ?? '');
      setNetBedrockAddr(res.server.bedrock_public_address ?? '');
      setNetStatusMsg(
        bedrockPortOrToggleChanged
          ? 'Network settings updated. Restart the server if Bedrock UDP port changed.'
          : 'Public address updated live — takes effect immediately with zero server downtime.',
      );
    } catch (err) {
      setActionError(err instanceof ApiError ? err.message : 'Failed to update network settings.');
    } finally {
      setNetSaving(false);
    }
  };

  if (loading) {
    return <LoadingSkeleton label="Connecting to server workspace..." rows={5} />;
  }

  if (error || !server) {
    return (
      <ErrorState
        title="Unable to load server"
        message={error ?? 'Server not found.'}
        onRetry={() => void loadDetail(false)}
      />
    );
  }

  const isRunning = server.status === 'online' || server.status === 'starting';
  const isSleeping = server.status === 'sleeping';
  const canSleepNow = server.status === 'online' || server.status === 'stopped';
  const javaAddress = resolveJavaAddress(server, networkEndpoints);
  const bedrockAddress = resolveBedrockAddress(server, networkEndpoints);
  const badge: { tone: BadgeTone; label: string } =
    server.status === 'online'
      ? { tone: 'ok', label: 'Online' }
      : server.status === 'starting'
        ? { tone: 'warn', label: 'Starting' }
        : server.status === 'sleeping'
          ? { tone: 'warn', label: 'Sleeping' }
          : server.status === 'crashed'
            ? { tone: 'danger', label: 'Crashed' }
            : { tone: 'neutral', label: 'Stopped' };

  return (
    <div className="space-y-6">
      {/* Header & Power Bar */}
      <div className="flex flex-col gap-4 lg:flex-row lg:items-end lg:justify-between">
        <div>
          <button
            type="button"
            onClick={onBack}
            className="group inline-flex min-h-[36px] items-center gap-1.5 text-[13px] font-[550] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
          >
            <ArrowLeft
              size={14}
              aria-hidden="true"
              className="transition-transform duration-150 group-hover:-translate-x-0.5"
            />
            <span>All servers</span>
          </button>

          <div className="mt-1 flex flex-wrap items-center gap-3">
            <h1 className="text-page-title text-[var(--text-primary)]">{server.name}</h1>
            {canEditConfig && (
              <button
                type="button"
                aria-label="Rename server"
                title="Rename server"
                onClick={() => {
                  setRenameInput(server.name);
                  setRenameError(null);
                  setRenameOpen(true);
                }}
                className="inline-flex h-8 w-8 items-center justify-center rounded-[8px] text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
              >
                <Pencil size={14} aria-hidden="true" />
              </button>
            )}
            <StatusBadge tone={badge.tone} label={badge.label} />
          </div>

          <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-2 text-[12.5px] text-[var(--text-muted)]">
            <span className="font-mono-tabular">
              {server.software} {server.mc_version} · Java {server.java_version} · {server.jvm_preset.toUpperCase()}
            </span>
            <span aria-hidden="true">·</span>
            <span className="inline-flex items-center gap-1.5">
              <span className="text-[11.5px]">Java:</span>
              <span className="font-mono-tabular text-[var(--text-primary)]">{javaAddress}</span>
              <CopyButton value={javaAddress} label="Copy Java IP" compact />
            </span>
            {server.bedrock_enabled && (
              <>
                <span aria-hidden="true">·</span>
                <span className="inline-flex items-center gap-1.5">
                  <span className="text-[11.5px]">Bedrock:</span>
                  <span className="font-mono-tabular text-[var(--accent-text)]">{bedrockAddress}</span>
                  <CopyButton value={bedrockAddress} label="Copy Bedrock IP" compact />
                </span>
              </>
            )}
          </div>
        </div>

        {canPower && (
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="primary"
              size="sm"
              disabled={isRunning || powerBusy !== null}
              loading={powerBusy === 'start'}
              onClick={() => void triggerPower('start')}
            >
              <Play size={14} aria-hidden="true" />
              <span>{isSleeping ? 'Wake' : 'Start'}</span>
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={!isRunning || powerBusy !== null}
              loading={powerBusy === 'restart'}
              onClick={() => void triggerPower('restart')}
            >
              <RotateCw size={14} aria-hidden="true" />
              <span>Restart</span>
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={!canSleepNow || powerBusy !== null}
              loading={powerBusy === 'sleep'}
              onClick={() => void triggerPower('sleep')}
            >
              <Moon size={14} aria-hidden="true" />
              <span>Sleep</span>
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={(!isRunning && !isSleeping) || powerBusy !== null}
              loading={powerBusy === 'stop'}
              onClick={() => void triggerPower('stop')}
            >
              <Square size={14} aria-hidden="true" />
              <span>Stop</span>
            </Button>
            <Button
              variant="danger"
              size="sm"
              disabled={!isRunning || powerBusy !== null}
              loading={powerBusy === 'kill'}
              onClick={() => setKillConfirmOpen(true)}
            >
              <Skull size={14} aria-hidden="true" />
              <span>Kill</span>
            </Button>
          </div>
        )}
      </div>

      {actionError && (
        <div role="alert" className="rounded-[10px] bg-[var(--danger-tint)] px-4 py-3 text-[13px] font-medium text-[var(--danger-text)]">
          {actionError}
        </div>
      )}

      {server.last_oom_killed && (
        <div role="alert" className="flex items-start gap-3 rounded-[10px] bg-[var(--danger-tint)] p-4 text-[13px] text-[var(--danger-text)]">
          <AlertTriangle size={18} className="mt-0.5 shrink-0" aria-hidden="true" />
          <div>
            <p className="font-semibold">Server stopped because memory exceeded {server.container_memory_mb} MB</p>
            <p className="mt-0.5 opacity-90">
              JVM heap ({server.memory_mb} MB) plus overhead hit the memory limit. Reduce heavy mods/plugins or increase RAM before restarting.
            </p>
          </div>
        </div>
      )}

      {isSleeping && (
        <div
          role="status"
          className="flex flex-wrap items-center justify-between gap-3 rounded-[10px] bg-[var(--warn-tint)] px-4 py-3 text-[13px] text-[var(--warn-text)]"
        >
          <div className="flex items-center gap-2.5">
            <Moon size={16} className="shrink-0" aria-hidden="true" />
            <span>
              <strong>Server is sleeping:</strong> the Minecraft container is stopped (RAM is freed and day count is paused). Any player joining{' '}
              <code className="font-mono-tabular">{javaAddress}</code> will wake the server automatically.
            </span>
          </div>
          {canPower && (
            <Button
              variant="secondary"
              size="sm"
              loading={powerBusy === 'start'}
              disabled={powerBusy !== null}
              onClick={() => void triggerPower('start')}
            >
              Wake now
            </Button>
          )}
        </div>
      )}

      {/* Workspace Tabs */}
      <div className="max-w-full overflow-x-auto overscroll-x-contain pb-1">
        <SegmentedTabs
          ariaLabel="Server workspace sections"
          value={workspaceTab}
          onChange={setWorkspaceTab}
          items={[
            { id: 'console', label: 'Console' },
            { id: 'content', label: 'Mods & Plugins' },
            ...(canReadFiles ? [{ id: 'files' as const, label: 'Files' }] : []),
            { id: 'properties', label: 'Properties' },
            { id: 'world', label: 'World' },
            { id: 'players', label: 'Players' },
            ...(canManageBackups ? [{ id: 'backups' as const, label: 'Backups' }] : []),
            { id: 'sleep', label: 'Auto-Sleep' },
            { id: 'crash', label: 'Crash Analyzer' },
            { id: 'network', label: 'Network' },
          ]}
        />
      </div>

      {workspaceTab === 'console' ? (
        <div className="space-y-6">
          {/* Real-time Telemetry Strip */}
          <section aria-label="Server telemetry" className="surface-card p-4 sm:p-5">
            <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
              <div>
                <p className="text-micro-label">CPU Usage</p>
                <p className="text-metric-lg mt-1 text-[var(--text-primary)]">
                  {isRunning ? `${stats.cpu_percent.toFixed(1)}%` : '0.0%'}
                </p>
              </div>
              <div>
                <p className="text-micro-label">RAM Usage</p>
                <p className="text-metric-lg mt-1 text-[var(--text-primary)]">
                  {isRunning ? formatBytes(stats.memory_usage_bytes) : '0 B'} / {server.container_memory_mb} MB
                </p>
              </div>
              <div>
                <p className="text-micro-label">Allocated Heap</p>
                <p className="text-metric-lg mt-1 text-[var(--accent-text)]">{server.memory_mb} MB</p>
              </div>
              <div>
                <p className="text-micro-label">Network RX / TX</p>
                <p className="text-metric-lg mt-1 text-[var(--text-primary)]">
                  {formatBytes(stats.net_rx_bytes)} / {formatBytes(stats.net_tx_bytes)}
                </p>
              </div>
            </div>
          </section>

          {/* Live ANSI Console */}
          <section aria-label="Live server console" className="surface-card overflow-clip">
            <div className="flex flex-col gap-3 border-b border-[var(--ring-subtle)] px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
              <div className="flex flex-wrap items-center gap-3">
                <StatusBadge
                  tone={wsConnected ? 'ok' : 'warn'}
                  label={wsConnected ? 'Live stream' : 'Reconnecting'}
                />
                <span className="font-mono-tabular rounded-[6px] bg-[var(--bg-elevated)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]">
                  {formatTimezoneBadge(panelTimezone)}
                </span>
                <SegmentedTabs
                  ariaLabel="Filter console log level"
                  value={logFilter}
                  onChange={setLogFilter}
                  items={[
                    { id: 'all', label: 'All' },
                    { id: 'warn', label: 'Warn' },
                    { id: 'error', label: 'Error' },
                  ]}
                />
              </div>

              <div className="flex items-center gap-2">
                <label htmlFor="console-log-filter" className="sr-only">
                  Search console logs
                </label>
                <input
                  id="console-log-filter"
                  type="search"
                  placeholder="Filter logs..."
                  value={logQuery}
                  onChange={(e) => setLogQuery(e.target.value)}
                  className="min-h-[44px] sm:min-h-[32px] w-full sm:w-[190px] rounded-[8px] bg-[var(--bg-elevated)] px-2.5 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
                />
                <Button variant="ghost" size="sm" onClick={() => setLines([])}>
                  Clear
                </Button>
              </div>
            </div>

            <div className="relative">
              <div
                ref={logContainerRef}
                onScroll={handleLogScroll}
                className="h-[420px] overflow-y-auto overscroll-contain [overflow-anchor:none] [scrollbar-gutter:stable] bg-[var(--bg-console)] px-4 py-3 font-mono-tabular text-[12.5px] leading-[1.6] text-zinc-200"
              >
                {filteredLines.length === 0 ? (
                  <p className="py-6 text-zinc-500">
                    {isRunning
                      ? 'Waiting for server stdout/stderr output...'
                      : isSleeping
                        ? 'Server is sleeping. Join in Minecraft or press Wake to resume.'
                        : 'Server is stopped. Press Start to boot the server and stream logs.'}
                  </p>
                ) : (
                  filteredLines.map((line, idx) => (
                    <div key={idx} className="whitespace-pre-wrap break-words">
                      {parseAnsiLine(line).map((seg, segIdx) => (
                        <span key={segIdx} className={seg.className}>
                          {seg.text}
                        </span>
                      ))}
                    </div>
                  ))
                )}
              </div>

              {!autoScroll && (
                <button
                  type="button"
                  onClick={() => {
                    setAutoScroll(true);
                    if (logContainerRef.current) {
                      logContainerRef.current.scrollTop = logContainerRef.current.scrollHeight;
                    }
                  }}
                  className="absolute right-4 bottom-4 inline-flex min-h-[32px] items-center gap-1.5 rounded-full bg-[var(--accent)] px-3 text-[12px] font-semibold text-[var(--accent-ink)] shadow-lg"
                >
                  <ArrowDown size={13} aria-hidden="true" />
                  <span>Jump to latest</span>
                </button>
              )}
            </div>

            <form
              onSubmit={handleSendCommand}
              className="flex items-center gap-2 border-t border-[var(--ring-subtle)] bg-[var(--bg-surface)] px-3 py-2.5"
            >
              <label htmlFor="console-cmd-input" className="sr-only">
                Server command
              </label>
              <span aria-hidden="true" className="font-mono-tabular pl-1 text-[13px] font-bold text-[var(--accent-text)]">
                &gt;
              </span>
              <input
                id="console-cmd-input"
                type="text"
                disabled={!isRunning || !canWriteConsole}
                placeholder={
                  !canWriteConsole
                    ? 'Console command input disabled by permissions'
                    : isRunning
                      ? 'Type a Minecraft command (e.g. list, help, stop)...'
                      : 'Start the server to send commands'
                }
                value={commandInput}
                onChange={(e) => setCommandInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'ArrowUp' && history.length > 0) {
                    e.preventDefault();
                    const nextIdx = Math.min(historyIdx + 1, history.length - 1);
                    setHistoryIdx(nextIdx);
                    setCommandInput(history[nextIdx]);
                  } else if (e.key === 'ArrowDown') {
                    e.preventDefault();
                    if (historyIdx <= 0) {
                      setHistoryIdx(-1);
                      setCommandInput('');
                    } else {
                      const nextIdx = historyIdx - 1;
                      setHistoryIdx(nextIdx);
                      setCommandInput(history[nextIdx]);
                    }
                  }
                }}
                className="font-mono-tabular min-h-[44px] sm:min-h-[36px] flex-1 bg-transparent px-1 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none"
              />
              <Button
                type="submit"
                variant="primary"
                size="sm"
                disabled={!isRunning || !canWriteConsole || !commandInput.trim()}
              >
                <Send size={13} aria-hidden="true" />
                <span>Send</span>
              </Button>
            </form>
          </section>

          {/* Owner-only Runtime Details & Deletion */}
          {(isOwner || canDelete) && (
            <section className="surface-card flex flex-col gap-4 p-5 sm:flex-row sm:items-center sm:justify-between">
              {isOwner ? (
                <div className="space-y-1 text-[12.5px] text-[var(--text-muted)]">
                  <p>
                    Runtime Image:{' '}
                    <code className="font-mono-tabular text-[var(--text-primary)]">{server.docker_image}</code>
                  </p>
                  <p>
                    Container ID:{' '}
                    <code className="font-mono-tabular text-[var(--text-primary)]">
                      {server.container_id ? server.container_id.slice(0, 12) : 'Not created yet'}
                    </code>
                  </p>
                </div>
              ) : (
                <div className="text-[12.5px] text-[var(--text-muted)]">
                  Server version: <span className="font-mono-tabular text-[var(--text-primary)]">{server.software} {server.mc_version}</span>
                </div>
              )}

              {canDelete && (
                <Button variant="danger" size="sm" onClick={() => setDeleteConfirmOpen(true)}>
                  <Trash2 size={14} aria-hidden="true" />
                  <span>Delete server</span>
                </Button>
              )}
            </section>
          )}
        </div>
      ) : workspaceTab === 'content' ? (
        <ServerContentHub
          server={server}
          networkEndpoints={networkEndpoints}
          canManage={canManageMods}
          onServerUpdated={() => loadDetail(true)}
        />
      ) : workspaceTab === 'files' ? (
        <ServerFileManager serverId={server.id} canWrite={canWriteFiles} />
      ) : workspaceTab === 'properties' ? (
        <ServerPropertiesEditor
          serverId={server.id}
          serverName={server.name}
          canEdit={canEditConfig}
        />
      ) : workspaceTab === 'world' ? (
        <ServerWorldPanel
          serverId={server.id}
          serverName={server.name}
          canEdit={canEditConfig}
          onWorldChanged={() => void loadDetail(true)}
        />
      ) : workspaceTab === 'players' ? (
        <ServerPlayersManager serverId={server.id} canManage={canManagePlayers} />
      ) : workspaceTab === 'backups' ? (
        <ServerBackupsPanel
          serverId={server.id}
          serverName={server.name}
          timezone={panelTimezone}
          onRestored={() => void loadDetail(true)}
        />
      ) : workspaceTab === 'sleep' ? (
        <ServerSleepPanel
          server={server}
          canEdit={canEditNetwork}
          canPower={canPower}
          onServerUpdated={setServer}
          onPowerAction={(act) => triggerPower(act)}
          powerBusy={powerBusy}
        />
      ) : workspaceTab === 'crash' ? (
        <ServerCrashPanel serverId={server.id} timezone={panelTimezone} />
      ) : (
        <section className="surface-card p-5 sm:p-6">
          <h2 className="text-[16px] font-semibold text-[var(--text-primary)]">
            Public Addresses & Bedrock UDP
          </h2>
          <p className="mt-1 text-[13px] text-[var(--text-muted)]">
            Leave custom address fields blank to inherit global Settings dynamically, or set a per-server override with zero downtime.
          </p>

          <div className="mt-4 flex flex-wrap items-center justify-between gap-3 rounded-[10px] bg-[var(--bg-elevated)] px-4 py-3 shadow-[inset_0_0_0_1px_var(--ring-subtle)]">
            <div className="min-w-0">
              <div className="text-[11.5px] font-medium uppercase tracking-[0.04em] text-[var(--text-muted)]">
                Live Effective Java Address
              </div>
              <div className="mt-0.5 flex items-center gap-2">
                <span className="font-mono-tabular truncate text-[13.5px] font-semibold text-[var(--text-primary)]">
                  {javaAddress}
                </span>
                <CopyButton value={javaAddress} label="Copy live Java address" compact />
              </div>
            </div>
            <StatusBadge
              tone={server.public_address?.trim() ? 'warn' : 'ok'}
              label={server.public_address?.trim() ? 'Custom Override' : 'Dynamic (Global Default)'}
            />
          </div>

          <form onSubmit={handleSaveNetwork} className="mt-5 grid grid-cols-1 gap-4 sm:grid-cols-2">
            <div className="space-y-1.5">
              <FormField
                label={`Custom Java Address Override (blank = dynamic :${server.port})`}
                placeholder={resolveJavaAddress({ port: server.port, public_address: null }, networkEndpoints)}
                disabled={!canEditNetwork}
                className="font-mono-tabular"
                value={netJavaAddr}
                onChange={(e) => setNetJavaAddr(e.target.value)}
              />
              {canEditNetwork && netJavaAddr.trim().length > 0 && (
                <button
                  type="button"
                  onClick={() => setNetJavaAddr('')}
                  className="text-[12px] font-medium text-[var(--accent-text)] hover:underline"
                >
                  Use global default (clear override)
                </button>
              )}
            </div>
            <FormField
              label="Local Java TCP Port"
              type="number"
              disabled
              className="font-mono-tabular opacity-75"
              value={server.port}
            />

            <div className="sm:col-span-2">
              <label className="flex items-center gap-2.5 text-[13px]">
                <input
                  type="checkbox"
                  disabled={!canEditNetwork}
                  checked={netBedrockEnabled}
                  onChange={(e) => setNetBedrockEnabled(e.target.checked)}
                  className="h-4 w-4 accent-[var(--accent)]"
                />
                <span className="font-medium text-[var(--text-primary)]">
                  Expose Bedrock UDP port for GeyserMC crossplay
                </span>
              </label>
            </div>

            <FormField
              label="Local Bedrock UDP Port"
              type="number"
              min={1024}
              max={65535}
              disabled={!canEditNetwork || !netBedrockEnabled}
              className="font-mono-tabular"
              value={netBedrockPort}
              onChange={(e) => setNetBedrockPort(Number.parseInt(e.target.value || '19132', 10))}
            />
            <div className="space-y-1.5">
              <FormField
                label="Custom Bedrock Address Override (blank = dynamic)"
                placeholder={networkEndpoints?.public_bedrock_address || 'bedrock.example.com:19132'}
                disabled={!canEditNetwork || !netBedrockEnabled}
                className="font-mono-tabular"
                value={netBedrockAddr}
                onChange={(e) => setNetBedrockAddr(e.target.value)}
              />
              {canEditNetwork && netBedrockEnabled && netBedrockAddr.trim().length > 0 && (
                <button
                  type="button"
                  onClick={() => setNetBedrockAddr('')}
                  className="text-[12px] font-medium text-[var(--accent-text)] hover:underline"
                >
                  Use global default (clear override)
                </button>
              )}
            </div>

            {netStatusMsg && (
              <div className="sm:col-span-2 rounded-[8px] bg-[var(--accent-tint)] px-3 py-2 text-[13px] font-medium text-[var(--accent-text)]">
                {netStatusMsg}
              </div>
            )}

            {canEditNetwork && (
              <div className="sm:col-span-2 flex justify-end">
                <Button type="submit" variant="primary" loading={netSaving}>
                  Save network configuration
                </Button>
              </div>
            )}
          </form>
        </section>
      )}

      {/* Kill Confirmation Modal */}
      <Dialog
        open={killConfirmOpen}
        onClose={() => setKillConfirmOpen(false)}
        title={`Force kill ${server.name}?`}
        description="Terminates the Java process immediately without saving chunks. Use Stop unless the server is frozen."
      >
        <div className="flex justify-end gap-2">
          <Button variant="secondary" autoFocus onClick={() => setKillConfirmOpen(false)}>
            Cancel
          </Button>
          <Button
            variant="danger"
            onClick={() => {
              setKillConfirmOpen(false);
              void triggerPower('kill');
            }}
          >
            Force kill
          </Button>
        </div>
      </Dialog>

      {/* Delete Confirmation Modal */}
      <Dialog
        open={deleteConfirmOpen}
        onClose={() => setDeleteConfirmOpen(false)}
        title={`Delete ${server.name}?`}
        description="Removes this server and its configuration from ObsidianDeck."
      >
        <div className="space-y-4">
          <label className="flex items-center gap-2.5 text-[13px]">
            <input
              type="checkbox"
              checked={deleteFiles}
              onChange={(e) => setDeleteFiles(e.target.checked)}
              className="h-4 w-4 accent-[var(--danger-fill)]"
            />
            <span className="text-[var(--text-primary)]">
              Also permanently delete world, configs, and JAR files from disk
            </span>
          </label>

          <div className="flex justify-end gap-2">
            <Button variant="secondary" autoFocus onClick={() => setDeleteConfirmOpen(false)}>
              Cancel
            </Button>
            <Button variant="danger" loading={deleting} onClick={() => void handleDelete()}>
              Delete server
            </Button>
          </div>
        </div>
      </Dialog>

      {/* Rename Server Modal */}
      <Dialog
        open={renameOpen}
        onClose={() => !renaming && setRenameOpen(false)}
        title="Rename Server"
        description="Updates the display name in ObsidianDeck without touching files or restarting the server."
      >
        <form
          onSubmit={async (e) => {
            e.preventDefault();
            const trimmed = renameInput.trim();
            if (trimmed.length < 2 || trimmed.length > 48) {
              setRenameError('Server name must be between 2 and 48 characters.');
              return;
            }
            setRenameError(null);
            setRenaming(true);
            try {
              const res = await api.renameServer(server.id, trimmed);
              setServer(res.server);
              onTitleChange(res.server.name);
              setRenameOpen(false);
            } catch (err) {
              setRenameError(err instanceof ApiError ? err.message : 'Unable to rename server.');
            } finally {
              setRenaming(false);
            }
          }}
          className="space-y-4"
        >
          <FormField
            label="New Server Name"
            minLength={2}
            maxLength={48}
            required
            value={renameInput}
            onChange={(e) => setRenameInput(e.target.value)}
          />
          {renameError && (
            <p role="alert" className="text-[13px] font-medium text-[var(--danger-text)]">
              {renameError}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <Button variant="secondary" disabled={renaming} onClick={() => setRenameOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" loading={renaming}>
              Save name
            </Button>
          </div>
        </form>
      </Dialog>
    </div>
  );
}

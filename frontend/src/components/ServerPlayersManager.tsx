import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { Ban, RefreshCw, Shield, ShieldCheck, ShieldOff, UserCheck, UserMinus, UserPlus, UserX } from 'lucide-react';
import { Button } from './ui/Button';
import { FormField } from './ui/FormField';
import { SegmentedTabs } from './ui/SegmentedTabs';
import { EmptyState, ErrorState, LoadingSkeleton } from './ui/StateViews';
import { StatusBadge } from './ui/StatusBadge';
import {
  api,
  ApiError,
  type PlayerActionKind,
  type PlayersDirectoryResponse,
} from '../lib/api';

interface ServerPlayersManagerProps {
  serverId: string;
  canManage: boolean;
}

type PlayerTab = 'online' | 'offline' | 'whitelist' | 'banned' | 'ops';

function PlayerAvatar({ name }: { name: string }) {
  const [imgFailed, setImgFailed] = useState(false);
  if (imgFailed) {
    return (
      <span
        aria-hidden="true"
        className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[7px] bg-[var(--accent-tint)] font-mono-tabular text-[12px] font-bold text-[var(--accent-text)]"
      >
        {name.slice(0, 2).toUpperCase()}
      </span>
    );
  }
  return (
    <img
      src={`https://mc-heads.net/avatar/${encodeURIComponent(name)}/32`}
      alt=""
      width={32}
      height={32}
      onError={() => setImgFailed(true)}
      className="h-8 w-8 shrink-0 rounded-[7px] bg-[var(--bg-elevated)]"
    />
  );
}

export function ServerPlayersManager({ serverId, canManage }: ServerPlayersManagerProps) {
  const [data, setData] = useState<PlayersDirectoryResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [subTab, setSubTab] = useState<PlayerTab>('online');

  const [username, setUsername] = useState('');
  const [reason, setReason] = useState('');
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);

  const loadPlayers = useCallback(
    async (silent = false) => {
      if (!silent) {
        setLoading(true);
        setError(null);
      }
      try {
        const res = await api.getPlayers(serverId);
        setData(res);
      } catch (err) {
        if (!silent) {
          setError(err instanceof ApiError ? err.message : 'Unable to load player records.');
        }
      } finally {
        if (!silent) setLoading(false);
      }
    },
    [serverId],
  );

  useEffect(() => {
    void loadPlayers(false);
    const timer = window.setInterval(() => {
      void loadPlayers(true);
    }, 10000);
    return () => window.clearInterval(timer);
  }, [loadPlayers]);

  const runAction = async (action: PlayerActionKind, targetUser = '', actionReason?: string) => {
    const isToggle = action === 'whitelist_on' || action === 'whitelist_off';
    const clean = targetUser.trim();
    if (!isToggle && !clean) return;
    setBusyAction(`${action}-${clean || 'global'}`);
    setNotice(null);
    try {
      const res = await api.playerAction(serverId, {
        action,
        username: isToggle ? undefined : clean,
        reason: actionReason?.trim() || undefined,
      });
      setNotice({
        tone: 'ok',
        text: isToggle
          ? action === 'whitelist_on'
            ? 'Whitelist enforcement diaktifkan (white-list=true).'
            : 'Whitelist enforcement dimatikan (white-list=false).'
          : res.dispatched_live
            ? `Sent command '${action}' for ${clean} to live server console.`
            : `Updated ${clean} (${action}) directly in server records.`,
      });
      if (!isToggle && clean === username.trim()) {
        setUsername('');
        setReason('');
      }
      await loadPlayers(false);
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Player action failed.',
      });
    } finally {
      setBusyAction(null);
    }
  };

  const handleQuickSubmit = (e: FormEvent, action: PlayerActionKind) => {
    e.preventDefault();
    void runAction(action, username, reason);
  };

  if (loading) {
    return <LoadingSkeleton label="Reading player records..." rows={4} />;
  }

  if (error || !data) {
    return (
      <ErrorState
        title="Could not load player records"
        message={error ?? 'Unavailable'}
        onRetry={() => void loadPlayers(false)}
      />
    );
  }

  const onlinePlayers = data.online_players ?? [];
  const offlinePlayers = data.offline_players ?? data.known ?? [];

  return (
    <div className="space-y-5">
      {canManage && (
        <section className="surface-card space-y-4 p-5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
                Quick Player Action
              </h2>
              <p className="mt-0.5 text-[12.5px] text-[var(--text-muted)]">
                {data.online
                  ? 'Server is Online: actions execute live via console commands.'
                  : 'Server is Offline/Sleeping: OP, Whitelist, and Ban updates are written directly to JSON files.'}
              </p>
            </div>
            <StatusBadge
              tone={data.online ? 'ok' : 'neutral'}
              label={data.online ? 'Live Commands' : 'Offline JSON'}
            />
          </div>

          <form onSubmit={(e) => handleQuickSubmit(e, 'op')} className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <FormField
              label="Minecraft Username"
              required
              placeholder="PlayerName"
              className="font-mono-tabular"
              value={username}
              onChange={(e) => setUsername(e.target.value)}
            />
            <FormField
              label="Reason (for Ban / Kick)"
              placeholder="Optional reason"
              value={reason}
              onChange={(e) => setReason(e.target.value)}
            />
          </form>

          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="primary"
              size="sm"
              disabled={!username.trim() || busyAction !== null}
              onClick={() => void runAction('op', username)}
            >
              <Shield size={14} aria-hidden="true" />
              <span>Make OP</span>
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={!username.trim() || busyAction !== null}
              onClick={() => void runAction('whitelist_add', username)}
            >
              <UserPlus size={14} aria-hidden="true" />
              <span>Add Whitelist</span>
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={!username.trim() || !data.online || busyAction !== null}
              onClick={() => void runAction('kick', username, reason)}
            >
              <UserMinus size={14} aria-hidden="true" />
              <span>Kick</span>
            </Button>
            <Button
              variant="danger"
              size="sm"
              disabled={!username.trim() || busyAction !== null}
              onClick={() => void runAction('ban', username, reason)}
            >
              <Ban size={14} aria-hidden="true" />
              <span>Ban Player</span>
            </Button>
          </div>
        </section>
      )}

      {notice && (
        <div
          role="status"
          className={`rounded-[10px] px-4 py-2.5 text-[13px] font-medium ${
            notice.tone === 'ok'
              ? 'bg-[var(--accent-tint)] text-[var(--accent-text)]'
              : 'bg-[var(--danger-tint)] text-[var(--danger-text)]'
          }`}
        >
          {notice.text}
        </div>
      )}

      <div className="flex flex-wrap items-center justify-between gap-3">
        <SegmentedTabs
          ariaLabel="Player lists"
          value={subTab}
          onChange={setSubTab}
          items={[
            { id: 'online', label: 'Online', count: onlinePlayers.length },
            { id: 'offline', label: 'Offline', count: offlinePlayers.length },
            { id: 'whitelist', label: 'Whitelist', count: data.whitelist.length },
            { id: 'banned', label: 'Blacklist', count: data.banned.length },
            { id: 'ops', label: 'Operators', count: data.ops.length },
          ]}
        />
        <Button variant="secondary" size="sm" onClick={() => void loadPlayers(false)}>
          <RefreshCw size={14} aria-hidden="true" />
          <span>Refresh</span>
        </Button>
      </div>

      {subTab === 'online' &&
        (onlinePlayers.length === 0 ? (
          <EmptyState
            title={data.online ? 'Tidak ada player yang sedang online' : 'Server sedang tidak online'}
            description={
              data.online
                ? 'Player yang sedang aktif bermain di server akan muncul otomatis di sini.'
                : 'Nyalakan server untuk melihat daftar player yang sedang online.'
            }
          />
        ) : (
          <div className="surface-card divide-y divide-[var(--ring-subtle)]">
            {onlinePlayers.map((entry) => (
              <div
                key={entry.name}
                className="flex flex-col gap-2 px-4 py-3 sm:flex-row sm:items-center sm:justify-between"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <PlayerAvatar name={entry.name} />
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span
                        aria-hidden="true"
                        className="h-2 w-2 shrink-0 rounded-full bg-emerald-400"
                      />
                      <p className="truncate text-[14px] font-semibold text-[var(--text-primary)]">
                        {entry.name}
                      </p>
                    </div>
                    {entry.uuid && (
                      <p className="font-mono-tabular truncate text-[11.5px] text-[var(--text-muted)]">
                        {entry.uuid}
                      </p>
                    )}
                  </div>
                </div>
                {canManage && (
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Button variant="ghost" size="sm" onClick={() => void runAction('op', entry.name)}>
                      OP
                    </Button>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => void runAction('whitelist_add', entry.name)}
                    >
                      Whitelist
                    </Button>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => void runAction('kick', entry.name, reason)}
                    >
                      Kick
                    </Button>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => void runAction('ban', entry.name, reason)}
                      className="hover:text-[var(--danger-text)]"
                    >
                      Ban
                    </Button>
                  </div>
                )}
              </div>
            ))}
          </div>
        ))}

      {subTab === 'offline' &&
        (offlinePlayers.length === 0 ? (
          <EmptyState
            title="Belum ada player offline tercatat"
            description="Player yang pernah join dan sedang offline akan tampil di sini (dari usercache.json)."
          />
        ) : (
          <div className="surface-card divide-y divide-[var(--ring-subtle)]">
            {offlinePlayers.map((entry) => (
              <div
                key={`${entry.uuid}-${entry.name}`}
                className="flex flex-col gap-2 px-4 py-3 sm:flex-row sm:items-center sm:justify-between"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <PlayerAvatar name={entry.name} />
                  <div className="min-w-0">
                    <p className="truncate text-[14px] font-semibold text-[var(--text-primary)]">
                      {entry.name}
                    </p>
                    <p className="font-mono-tabular truncate text-[11.5px] text-[var(--text-muted)]">
                      {entry.uuid}
                    </p>
                  </div>
                </div>
                {canManage && (
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Button variant="ghost" size="sm" onClick={() => void runAction('op', entry.name)}>
                      OP
                    </Button>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => void runAction('whitelist_add', entry.name)}
                    >
                      Whitelist
                    </Button>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => void runAction('ban', entry.name, reason)}
                      className="hover:text-[var(--danger-text)]"
                    >
                      Ban
                    </Button>
                  </div>
                )}
              </div>
            ))}
          </div>
        ))}

      {subTab === 'whitelist' && (
        <div className="space-y-3">
          <div className="surface-card flex flex-wrap items-center justify-between gap-3 px-4 py-3">
            <div className="flex items-center gap-2.5">
              <StatusBadge
                tone={data.whitelist_enabled ? 'ok' : 'neutral'}
                label={data.whitelist_enabled ? 'Whitelist Active' : 'Whitelist Off'}
              />
              <span className="text-[12.5px] text-[var(--text-muted)]">
                {data.whitelist_enabled
                  ? 'Hanya player di daftar whitelist yang diizinkan masuk.'
                  : 'Semua player bisa join kecuali yang dibanned.'}
              </span>
            </div>
            {canManage && (
              <Button
                variant={data.whitelist_enabled ? 'secondary' : 'primary'}
                size="sm"
                disabled={busyAction !== null}
                onClick={() =>
                  void runAction(data.whitelist_enabled ? 'whitelist_off' : 'whitelist_on')
                }
              >
                {data.whitelist_enabled ? (
                  <>
                    <ShieldOff size={14} aria-hidden="true" />
                    <span>Disable Whitelist</span>
                  </>
                ) : (
                  <>
                    <ShieldCheck size={14} aria-hidden="true" />
                    <span>Enable Whitelist</span>
                  </>
                )}
              </Button>
            )}
          </div>

          {data.whitelist.length === 0 ? (
            <EmptyState
              title="Whitelist is empty"
              description="Add usernames above when running with white-list enabled."
            />
          ) : (
            <div className="surface-card divide-y divide-[var(--ring-subtle)]">
              {data.whitelist.map((entry) => (
                <div key={entry.name} className="flex items-center justify-between gap-3 px-4 py-3">
                  <div className="flex min-w-0 items-center gap-3">
                    <PlayerAvatar name={entry.name} />
                    <p className="truncate text-[14px] font-semibold text-[var(--text-primary)]">
                      {entry.name}
                    </p>
                  </div>
                  {canManage && (
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => void runAction('whitelist_remove', entry.name)}
                      className="hover:text-[var(--danger-text)]"
                    >
                      <span>Remove</span>
                    </Button>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {subTab === 'banned' &&
        (data.banned.length === 0 ? (
          <EmptyState title="Blacklist (Banned) kosong" description="Player yang diban akan muncul di sini beserta alasan dan admin pemberi ban." />
        ) : (
          <div className="surface-card divide-y divide-[var(--ring-subtle)]">
            {data.banned.map((entry) => (
              <div
                key={entry.name}
                className="flex flex-col gap-2 px-4 py-3 sm:flex-row sm:items-center sm:justify-between"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <PlayerAvatar name={entry.name} />
                  <div className="min-w-0">
                    <p className="truncate text-[14px] font-semibold text-[var(--text-primary)]">
                      {entry.name}
                    </p>
                    <p className="truncate text-[12px] text-[var(--text-muted)]">
                      {entry.reason} · by {entry.source}
                    </p>
                  </div>
                </div>
                {canManage && (
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => void runAction('pardon', entry.name)}
                  >
                    <UserCheck size={14} aria-hidden="true" />
                    <span>Pardon</span>
                  </Button>
                )}
              </div>
            ))}
          </div>
        ))}

      {subTab === 'ops' &&
        (data.ops.length === 0 ? (
          <EmptyState
            title="No operators configured"
            description="Grant OP status above to allow trusted admins to run in-game commands."
          />
        ) : (
          <div className="surface-card divide-y divide-[var(--ring-subtle)]">
            {data.ops.map((entry) => (
              <div key={entry.name} className="flex items-center justify-between gap-3 px-4 py-3">
                <div className="flex min-w-0 items-center gap-3">
                  <PlayerAvatar name={entry.name} />
                  <div className="min-w-0">
                    <p className="truncate text-[14px] font-semibold text-[var(--text-primary)]">
                      {entry.name}
                    </p>
                    <p className="font-mono-tabular text-[11.5px] text-[var(--text-muted)]">
                      OP Level {entry.level}
                    </p>
                  </div>
                </div>
                {canManage && (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => void runAction('deop', entry.name)}
                    className="hover:text-[var(--danger-text)]"
                  >
                    <UserX size={14} aria-hidden="true" />
                    <span>Deop</span>
                  </Button>
                )}
              </div>
            ))}
          </div>
        ))}
    </div>
  );
}

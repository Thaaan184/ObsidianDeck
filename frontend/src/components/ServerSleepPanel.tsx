import { useEffect, useState, type FormEvent } from 'react';
import { Moon, Play, Save } from 'lucide-react';
import { Button } from './ui/Button';
import { FormField } from './ui/FormField';
import { StatusBadge } from './ui/StatusBadge';
import { api, ApiError, type ServerSummary } from '../lib/api';

interface ServerSleepPanelProps {
  server: ServerSummary;
  canEdit: boolean;
  canPower: boolean;
  onServerUpdated: (server: ServerSummary) => void;
  onPowerAction: (action: 'sleep' | 'start') => Promise<void>;
  powerBusy: string | null;
}

const MC_COLORS: Record<string, string> = {
  '0': '#000000',
  '1': '#0000AA',
  '2': '#00AA00',
  '3': '#00AAAA',
  '4': '#AA0000',
  '5': '#AA00AA',
  '6': '#FFAA00',
  '7': '#AAAAAA',
  '8': '#555555',
  '9': '#5555FF',
  a: '#55FF55',
  b: '#55FFFF',
  c: '#FF5555',
  d: '#FF55FF',
  e: '#FFFF55',
  f: '#FFFFFF',
};

const MOTD_PALETTE = [
  { code: '§e', label: 'Yellow', hex: '#FFFF55' },
  { code: '§b', label: 'Aqua', hex: '#55FFFF' },
  { code: '§a', label: 'Green', hex: '#55FF55' },
  { code: '§6', label: 'Gold', hex: '#FFAA00' },
  { code: '§c', label: 'Red', hex: '#FF5555' },
  { code: '§f', label: 'White', hex: '#FFFFFF' },
  { code: '§7', label: 'Gray', hex: '#AAAAAA' },
  { code: '§l', label: 'Bold', hex: '#E4E4E7' },
  { code: '§r', label: 'Reset', hex: '#A1A1AA' },
];

interface MotdSegment {
  text: string;
  color: string;
  bold: boolean;
  italic: boolean;
}

function parseMotdPreview(raw: string): MotdSegment[][] {
  const lines = raw.replace(/\r\n/g, '\n').split('\n').slice(0, 2);
  let color = '#AAAAAA';
  let bold = false;
  let italic = false;

  return lines.map((line) => {
    const segs: MotdSegment[] = [];
    let buf = '';
    const flush = () => {
      if (buf.length > 0) {
        segs.push({ text: buf, color, bold, italic });
        buf = '';
      }
    };
    for (let i = 0; i < line.length; i += 1) {
      const ch = line[i];
      if ((ch === '§' || ch === '&') && i + 1 < line.length) {
        const code = line[i + 1].toLowerCase();
        if (MC_COLORS[code]) {
          flush();
          color = MC_COLORS[code];
          bold = false;
          italic = false;
          i += 1;
          continue;
        }
        if (code === 'l') {
          flush();
          bold = true;
          i += 1;
          continue;
        }
        if (code === 'o') {
          flush();
          italic = true;
          i += 1;
          continue;
        }
        if (code === 'r') {
          flush();
          color = '#AAAAAA';
          bold = false;
          italic = false;
          i += 1;
          continue;
        }
      }
      buf += ch;
    }
    flush();
    return segs;
  });
}

function MotdListCard({
  serverName,
  versionLabel,
  motd,
}: {
  serverName: string;
  versionLabel: string;
  motd: string;
}) {
  const lines = parseMotdPreview(motd);
  return (
    <div className="rounded-[10px] bg-[#141418] p-3.5 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)]">
      <div className="flex items-center gap-3">
        <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-[6px] bg-gradient-to-br from-[#27272A] to-[#121215] font-mono-tabular text-[15px] font-bold text-[#34D399] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.1)]">
          {serverName.slice(0, 2).toUpperCase()}
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-center justify-between gap-2">
            <span className="truncate text-[13.5px] font-semibold text-white">{serverName}</span>
            <span className="font-mono-tabular shrink-0 text-[11.5px] text-amber-300">
              {versionLabel} · 0/20
            </span>
          </div>
          <div className="font-mono-tabular mt-1 space-y-0.5 text-[12.5px] leading-[1.35]">
            {lines.map((segs, idx) => (
              <div key={idx} className="min-h-[17px] truncate">
                {segs.length === 0 ? (
                  <span className="text-zinc-600">&nbsp;</span>
                ) : (
                  segs.map((s, sIdx) => (
                    <span
                      key={sIdx}
                      style={{
                        color: s.color,
                        fontWeight: s.bold ? 700 : 400,
                        fontStyle: s.italic ? 'italic' : 'normal',
                      }}
                    >
                      {s.text}
                    </span>
                  ))
                )}
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

export function ServerSleepPanel({
  server,
  canEdit,
  canPower,
  onServerUpdated,
  onPowerAction,
  powerBusy,
}: ServerSleepPanelProps) {
  const [enabled, setEnabled] = useState(server.auto_sleep_enabled);
  const [idleMinutes, setIdleMinutes] = useState(server.auto_sleep_idle_minutes || 30);
  const [sleepMotd, setSleepMotd] = useState(
    server.sleep_motd || '§e§lServer Sleeping\n§7Click to start the server!',
  );
  const [startingMotd, setStartingMotd] = useState(
    server.starting_motd || '§b§lServer Starting...\n§7Please wait a moment and reconnect!',
  );
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);

  useEffect(() => {
    setEnabled(server.auto_sleep_enabled);
    setIdleMinutes(server.auto_sleep_idle_minutes || 30);
    setSleepMotd(server.sleep_motd || '§e§lServer Sleeping\n§7Click to start the server!');
    setStartingMotd(
      server.starting_motd || '§b§lServer Starting...\n§7Please wait a moment and reconnect!',
    );
  }, [
    server.auto_sleep_enabled,
    server.auto_sleep_idle_minutes,
    server.sleep_motd,
    server.starting_motd,
  ]);

  const handleSave = async (e: FormEvent) => {
    e.preventDefault();
    if (!canEdit) return;
    setSaving(true);
    setNotice(null);
    try {
      const res = await api.updateServerSleep(server.id, {
        auto_sleep_enabled: enabled,
        auto_sleep_idle_minutes: Math.max(5, Math.min(1440, idleMinutes || 30)),
        sleep_motd: sleepMotd,
        starting_motd: startingMotd,
      });
      onServerUpdated(res.server);
      setNotice({
        tone: 'ok',
        text: res.server.auto_sleep_enabled
          ? `Auto-Sleep enabled: server will sleep automatically after ${res.server.auto_sleep_idle_minutes} minutes with no players online.`
          : 'Auto-Sleep settings saved (automatic sleep disabled).',
      });
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Failed to save Auto-Sleep settings.',
      });
    } finally {
      setSaving(false);
    }
  };

  const isSleeping = server.status === 'sleeping';
  const isOnlineOrStopped = server.status === 'online' || server.status === 'stopped';

  return (
    <div className="space-y-6">
      {/* Status & Manual Sleep / Wake */}
      <section className="surface-card flex flex-col gap-4 p-5 sm:flex-row sm:items-center sm:justify-between sm:p-6">
        <div className="space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <Moon size={16} className="text-[var(--accent-text)]" aria-hidden="true" />
            <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
              Auto-Sleep & Wake-on-Connect
            </h2>
            <StatusBadge
              tone={isSleeping ? 'warn' : enabled ? 'ok' : 'neutral'}
              label={isSleeping ? 'Sleeping' : enabled ? `Idle ${idleMinutes}m` : 'Disabled'}
            />
          </div>
          <p className="text-[13px] text-[var(--text-muted)]">
            When empty past the idle timeout, the Minecraft container stops cleanly (freeing RAM and pausing day count) while a lightweight proxy listens on port{' '}
            <code className="font-mono-tabular text-[var(--text-primary)]">{server.port}</code>. As soon as a player connects in Minecraft, the server boots automatically.
          </p>
        </div>

        {canPower && (
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            {isSleeping ? (
              <Button
                variant="primary"
                size="sm"
                loading={powerBusy === 'start'}
                disabled={powerBusy !== null}
                onClick={() => void onPowerAction('start')}
              >
                <Play size={14} aria-hidden="true" />
                <span>Wake Server Now</span>
              </Button>
            ) : (
              <Button
                variant="secondary"
                size="sm"
                loading={powerBusy === 'sleep'}
                disabled={!isOnlineOrStopped || powerBusy !== null}
                onClick={() => void onPowerAction('sleep')}
              >
                <Moon size={14} aria-hidden="true" />
                <span>Sleep Now</span>
              </Button>
            )}
          </div>
        )}
      </section>

      {notice && (
        <div
          role="status"
          className={`rounded-[10px] px-4 py-3 text-[13px] font-medium ${
            notice.tone === 'ok'
              ? 'bg-[var(--accent-tint)] text-[var(--accent-text)]'
              : 'bg-[var(--danger-tint)] text-[var(--danger-text)]'
          }`}
        >
          {notice.text}
        </div>
      )}

      <form onSubmit={handleSave} className="space-y-6">
        <section className="surface-card space-y-4 p-5 sm:p-6">
          <label className="flex items-center gap-2.5 text-[13.5px] font-medium text-[var(--text-primary)]">
            <input
              type="checkbox"
              disabled={!canEdit}
              checked={enabled}
              onChange={(e) => setEnabled(e.target.checked)}
              className="h-4 w-4 rounded accent-[var(--accent)]"
            />
            <span>Enable automatic sleep when server is empty</span>
          </label>

          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 sm:items-end">
            <FormField
              label="Idle Timeout (minutes with 0 players)"
              type="number"
              min={5}
              max={1440}
              disabled={!canEdit}
              className="font-mono-tabular"
              value={idleMinutes}
              onChange={(e) => setIdleMinutes(Number.parseInt(e.target.value || '30', 10))}
            />
            <div className="flex flex-wrap gap-1.5 pb-1">
              {[15, 30, 60, 120].map((mins) => (
                <button
                  key={mins}
                  type="button"
                  disabled={!canEdit}
                  onClick={() => setIdleMinutes(mins)}
                  className={`min-h-[32px] rounded-[7px] px-2.5 text-[12px] font-medium transition-colors ${
                    idleMinutes === mins
                      ? 'bg-[var(--accent-tint)] text-[var(--accent-text)] shadow-[inset_0_0_0_1px_var(--accent)]'
                      : 'bg-[var(--bg-elevated)] text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:text-[var(--text-primary)]'
                  }`}
                >
                  {mins} min
                </button>
              ))}
            </div>
          </div>
        </section>

        <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
          {/* Sleeping MOTD */}
          <section className="surface-card space-y-4 p-5 sm:p-6">
            <div>
              <h3 className="text-[14.5px] font-semibold text-[var(--text-primary)]">
                Sleeping MOTD
              </h3>
              <p className="mt-0.5 text-[12.5px] text-[var(--text-muted)]">
                Shown in the Minecraft multiplayer list while the server is sleeping.
              </p>
            </div>

            <MotdListCard
              serverName={server.name}
              versionLabel="Sleeping"
              motd={sleepMotd}
            />

            {canEdit && (
              <div className="flex flex-wrap gap-1.5">
                {MOTD_PALETTE.map((item) => (
                  <button
                    key={`sleep-${item.code}`}
                    type="button"
                    onClick={() => setSleepMotd((prev) => `${prev}${item.code}`)}
                    className="inline-flex min-h-[28px] items-center gap-1 rounded-[6px] bg-[var(--bg-elevated)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
                  >
                    <span
                      aria-hidden="true"
                      className="h-2 w-2 rounded-full"
                      style={{ backgroundColor: item.hex }}
                    />
                    <span className="font-mono-tabular">{item.code}</span>
                  </button>
                ))}
              </div>
            )}

            <textarea
              rows={2}
              disabled={!canEdit}
              maxLength={256}
              value={sleepMotd}
              onChange={(e) => setSleepMotd(e.target.value)}
              className="font-mono-tabular w-full rounded-[8px] bg-[var(--bg-elevated)] p-3 text-[13px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
            />
          </section>

          {/* Starting MOTD */}
          <section className="surface-card space-y-4 p-5 sm:p-6">
            <div>
              <h3 className="text-[14.5px] font-semibold text-[var(--text-primary)]">
                Starting / Waking MOTD
              </h3>
              <p className="mt-0.5 text-[12.5px] text-[var(--text-muted)]">
                Shown on the disconnect screen and server list right after a player triggers wake-up.
              </p>
            </div>

            <MotdListCard
              serverName={server.name}
              versionLabel="Starting..."
              motd={startingMotd}
            />

            {canEdit && (
              <div className="flex flex-wrap gap-1.5">
                {MOTD_PALETTE.map((item) => (
                  <button
                    key={`start-${item.code}`}
                    type="button"
                    onClick={() => setStartingMotd((prev) => `${prev}${item.code}`)}
                    className="inline-flex min-h-[28px] items-center gap-1 rounded-[6px] bg-[var(--bg-elevated)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
                  >
                    <span
                      aria-hidden="true"
                      className="h-2 w-2 rounded-full"
                      style={{ backgroundColor: item.hex }}
                    />
                    <span className="font-mono-tabular">{item.code}</span>
                  </button>
                ))}
              </div>
            )}

            <textarea
              rows={2}
              disabled={!canEdit}
              maxLength={256}
              value={startingMotd}
              onChange={(e) => setStartingMotd(e.target.value)}
              className="font-mono-tabular w-full rounded-[8px] bg-[var(--bg-elevated)] p-3 text-[13px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
            />
          </section>
        </div>

        {canEdit && (
          <div className="flex justify-end">
            <Button type="submit" variant="primary" loading={saving}>
              <Save size={14} aria-hidden="true" />
              <span>Save Auto-Sleep settings</span>
            </Button>
          </div>
        )}
      </form>
    </div>
  );
}

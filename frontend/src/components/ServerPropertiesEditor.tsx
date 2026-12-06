import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { AlertTriangle, RefreshCw, Save } from 'lucide-react';
import { Button } from './ui/Button';
import { FormField } from './ui/FormField';
import { ErrorState, LoadingSkeleton } from './ui/StateViews';
import { api, ApiError } from '../lib/api';

interface ServerPropertiesEditorProps {
  serverId: string;
  serverName: string;
  canEdit: boolean;
}

interface MotdSegment {
  text: string;
  color: string;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strike: boolean;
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
  { code: '§4', label: 'Dark Red', hex: '#AA0000' },
  { code: '§c', label: 'Red', hex: '#FF5555' },
  { code: '§a', label: 'Green', hex: '#55FF55' },
  { code: '§e', label: 'Yellow', hex: '#FFFF55' },
  { code: '§b', label: 'Aqua', hex: '#55FFFF' },
  { code: '§6', label: 'Gold', hex: '#FFAA00' },
  { code: '§f', label: 'White', hex: '#FFFFFF' },
  { code: '§7', label: 'Gray', hex: '#AAAAAA' },
  { code: '§l', label: 'Bold', hex: '#E4E4E7' },
  { code: '§o', label: 'Italic', hex: '#E4E4E7' },
  { code: '§r', label: 'Reset', hex: '#A1A1AA' },
];

function parseMinecraftMotd(raw: string): MotdSegment[][] {
  const lines = raw.replace(/\r\n/g, '\n').split('\n').slice(0, 2);
  let color = '#AAAAAA';
  let bold = false;
  let italic = false;
  let underline = false;
  let strike = false;

  return lines.map((line) => {
    const segments: MotdSegment[] = [];
    let buffer = '';
    const flush = () => {
      if (buffer.length > 0) {
        segments.push({ text: buffer, color, bold, italic, underline, strike });
        buffer = '';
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
          underline = false;
          strike = false;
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
        if (code === 'n') {
          flush();
          underline = true;
          i += 1;
          continue;
        }
        if (code === 'm') {
          flush();
          strike = true;
          i += 1;
          continue;
        }
        if (code === 'r') {
          flush();
          color = '#AAAAAA';
          bold = false;
          italic = false;
          underline = false;
          strike = false;
          i += 1;
          continue;
        }
      }
      buffer += ch;
    }
    flush();
    return segments;
  });
}

export function ServerPropertiesEditor({
  serverId,
  serverName,
  canEdit,
}: ServerPropertiesEditorProps) {
  const [props, setProps] = useState<Record<string, string>>({});
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const loadProperties = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await api.getProperties(serverId);
      setProps(res.properties);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Unable to load server.properties.');
    } finally {
      setLoading(false);
    }
  }, [serverId]);

  useEffect(() => {
    void loadProperties();
  }, [loadProperties]);

  const setVal = (key: string, value: string) => {
    setProps((prev) => ({ ...prev, [key]: value }));
  };

  const getBool = (key: string, fallback = false) => {
    const v = props[key];
    if (v === undefined) return fallback;
    return v.toLowerCase() === 'true';
  };

  const handleSave = async (e: FormEvent) => {
    e.preventDefault();
    if (!canEdit) return;
    setSaving(true);
    setNotice(null);
    setError(null);
    try {
      const keysToSave = [
        'motd',
        'max-players',
        'online-mode',
        'white-list',
        'enforce-whitelist',
        'difficulty',
        'gamemode',
        'pvp',
        'hardcore',
        'allow-flight',
        'level-name',
        'level-seed',
        'level-type',
        'view-distance',
        'simulation-distance',
        'max-tick-time',
        'spawn-protection',
      ];
      const updates: Record<string, string> = {};
      for (const k of keysToSave) {
        if (props[k] !== undefined) {
          updates[k] = props[k];
        }
      }
      const res = await api.updateProperties(serverId, updates);
      setProps(res.properties);
      setNotice('Saved server.properties. Restart the server to apply configuration changes.');
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to save server.properties.');
    } finally {
      setSaving(false);
    }
  };

  if (loading) {
    return <LoadingSkeleton label="Loading server.properties..." rows={5} />;
  }

  if (error && Object.keys(props).length === 0) {
    return (
      <ErrorState
        title="Could not load server.properties"
        message={error}
        onRetry={() => void loadProperties()}
      />
    );
  }

  const motdRaw = props.motd ?? serverName;
  const maxPlayers = props['max-players'] ?? '20';
  const motdLines = parseMinecraftMotd(motdRaw);

  return (
    <form onSubmit={handleSave} className="space-y-6">
      {/* Live Minecraft MOTD Preview */}
      <section className="surface-card space-y-4 p-5 sm:p-6">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
              Live Minecraft MOTD Preview
            </h2>
            <p className="mt-0.5 text-[12.5px] text-[var(--text-muted)]">
              Supports standard Minecraft color codes (§a, §4, §l) and up to 2 lines.
            </p>
          </div>
          <Button variant="secondary" size="sm" onClick={() => void loadProperties()}>
            <RefreshCw size={14} aria-hidden="true" />
            <span>Reload</span>
          </Button>
        </div>

        {/* Simulated Minecraft Server List Entry */}
        <div className="rounded-[10px] bg-[#141418] p-4 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)]">
          <div className="flex items-center gap-3.5">
            <div className="flex h-14 w-14 shrink-0 items-center justify-center rounded-[6px] bg-gradient-to-br from-[#27272A] to-[#121215] font-mono-tabular text-[18px] font-bold text-[#34D399] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.1)]">
              {serverName.slice(0, 2).toUpperCase()}
            </div>
            <div className="min-w-0 flex-1">
              <div className="flex items-center justify-between gap-2">
                <span className="truncate text-[14px] font-semibold text-white">{serverName}</span>
                <span className="font-mono-tabular shrink-0 text-[12px] text-zinc-400">
                  0/{maxPlayers}
                </span>
              </div>
              <div className="font-mono-tabular mt-1 space-y-0.5 text-[13px] leading-[1.35]">
                {motdLines.map((lineSegs, idx) => (
                  <div key={idx} className="min-h-[18px] truncate">
                    {lineSegs.length === 0 ? (
                      <span className="text-zinc-600">&nbsp;</span>
                    ) : (
                      lineSegs.map((seg, sIdx) => (
                        <span
                          key={sIdx}
                          style={{
                            color: seg.color,
                            fontWeight: seg.bold ? 700 : 400,
                            fontStyle: seg.italic ? 'italic' : 'normal',
                            textDecoration: `${seg.underline ? 'underline' : ''} ${
                              seg.strike ? 'line-through' : ''
                            }`.trim() || 'none',
                          }}
                        >
                          {seg.text}
                        </span>
                      ))
                    )}
                  </div>
                ))}
              </div>
            </div>
          </div>
        </div>

        {canEdit && (
          <div className="flex flex-wrap gap-1.5">
            {MOTD_PALETTE.map((item) => (
              <button
                key={item.code}
                type="button"
                onClick={() => setVal('motd', `${motdRaw}${item.code}`)}
                className="inline-flex min-h-[30px] items-center gap-1.5 rounded-[6px] bg-[var(--bg-elevated)] px-2 py-1 text-[11.5px] font-medium text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:shadow-[inset_0_0_0_1px_var(--ring-hover)]"
              >
                <span
                  aria-hidden="true"
                  className="h-2.5 w-2.5 rounded-full"
                  style={{ backgroundColor: item.hex }}
                />
                <span className="font-mono-tabular">{item.code}</span>
              </button>
            ))}
            <button
              type="button"
              onClick={() => {
                if (!motdRaw.includes('\n')) setVal('motd', `${motdRaw}\n`);
              }}
              className="min-h-[30px] rounded-[6px] bg-[var(--bg-elevated)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:text-[var(--text-primary)]"
            >
              + 2nd Line
            </button>
          </div>
        )}

        <div className="space-y-1.5">
          <label htmlFor="motd-textarea" className="block text-[13px] font-[550] text-[var(--text-primary)]">
            MOTD Text
          </label>
          <textarea
            id="motd-textarea"
            rows={2}
            disabled={!canEdit}
            value={motdRaw}
            onChange={(e) => setVal('motd', e.target.value)}
            className="font-mono-tabular w-full rounded-[8px] bg-[var(--bg-elevated)] p-3 text-[13px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
          />
        </div>
      </section>

      {error && (
        <div role="alert" className="rounded-[10px] bg-[var(--danger-tint)] px-4 py-3 text-[13px] text-[var(--danger-text)]">
          {error}
        </div>
      )}
      {notice && (
        <div role="status" className="rounded-[10px] bg-[var(--accent-tint)] px-4 py-3 text-[13px] font-medium text-[var(--accent-text)]">
          {notice}
        </div>
      )}

      {/* Structured Sections */}
      <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <section className="surface-card space-y-4 p-5">
          <h3 className="text-[14.5px] font-semibold text-[var(--text-primary)]">
            Access, Auth & Security
          </h3>

          <FormField
            label="Max Players"
            type="number"
            min={1}
            max={1000}
            disabled={!canEdit}
            className="font-mono-tabular"
            value={maxPlayers}
            onChange={(e) => setVal('max-players', e.target.value)}
          />

          <div className="space-y-2.5 pt-1 text-[13px]">
            <label className="flex items-start gap-2.5">
              <input
                type="checkbox"
                disabled={!canEdit}
                checked={getBool('online-mode', true)}
                onChange={(e) => setVal('online-mode', e.target.checked ? 'true' : 'false')}
                className="mt-0.5 h-4 w-4 accent-[var(--accent)]"
              />
              <span>
                <span className="font-medium text-[var(--text-primary)]">
                  Online Mode (Mojang Authentication)
                </span>
                <span className="block text-[12px] text-[var(--text-muted)]">
                  Disable only if friends join from offline/cracked launchers (online-mode=false).
                </span>
              </span>
            </label>

            <label className="flex items-center gap-2.5">
              <input
                type="checkbox"
                disabled={!canEdit}
                checked={getBool('white-list', false)}
                onChange={(e) => setVal('white-list', e.target.checked ? 'true' : 'false')}
                className="h-4 w-4 accent-[var(--accent)]"
              />
              <span className="font-medium text-[var(--text-primary)]">Whitelist Enabled</span>
            </label>

            <label className="flex items-center gap-2.5">
              <input
                type="checkbox"
                disabled={!canEdit}
                checked={getBool('enforce-whitelist', false)}
                onChange={(e) => setVal('enforce-whitelist', e.target.checked ? 'true' : 'false')}
                className="h-4 w-4 accent-[var(--accent)]"
              />
              <span className="font-medium text-[var(--text-primary)]">Enforce Whitelist on Reload</span>
            </label>
          </div>
        </section>

        <section className="surface-card space-y-4 p-5">
          <h3 className="text-[14.5px] font-semibold text-[var(--text-primary)]">Gameplay Rules</h3>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div className="space-y-1.5">
              <label htmlFor="prop-difficulty" className="block text-[13px] font-[550] text-[var(--text-primary)]">
                Difficulty
              </label>
              <select
                id="prop-difficulty"
                disabled={!canEdit}
                value={props.difficulty ?? 'normal'}
                onChange={(e) => setVal('difficulty', e.target.value)}
                className="min-h-[44px] sm:min-h-[38px] w-full rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[13px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
              >
                <option value="peaceful">Peaceful</option>
                <option value="easy">Easy</option>
                <option value="normal">Normal</option>
                <option value="hard">Hard</option>
              </select>
            </div>

            <div className="space-y-1.5">
              <label htmlFor="prop-gamemode" className="block text-[13px] font-[550] text-[var(--text-primary)]">
                Default Gamemode
              </label>
              <select
                id="prop-gamemode"
                disabled={!canEdit}
                value={props.gamemode ?? 'survival'}
                onChange={(e) => setVal('gamemode', e.target.value)}
                className="min-h-[44px] sm:min-h-[38px] w-full rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[13px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
              >
                <option value="survival">Survival</option>
                <option value="creative">Creative</option>
                <option value="adventure">Adventure</option>
                <option value="spectator">Spectator</option>
              </select>
            </div>
          </div>

          <div className="space-y-2.5 pt-1 text-[13px]">
            <label className="flex items-center gap-2.5">
              <input
                type="checkbox"
                disabled={!canEdit}
                checked={getBool('pvp', true)}
                onChange={(e) => setVal('pvp', e.target.checked ? 'true' : 'false')}
                className="h-4 w-4 accent-[var(--accent)]"
              />
              <span className="font-medium text-[var(--text-primary)]">Allow PvP Combat</span>
            </label>

            <label className="flex items-center gap-2.5">
              <input
                type="checkbox"
                disabled={!canEdit}
                checked={getBool('allow-flight', false)}
                onChange={(e) => setVal('allow-flight', e.target.checked ? 'true' : 'false')}
                className="h-4 w-4 accent-[var(--accent)]"
              />
              <span className="font-medium text-[var(--text-primary)]">
                Allow Flight (Recommended for modded packs & vehicles)
              </span>
            </label>

            <label className="flex items-center gap-2.5">
              <input
                type="checkbox"
                disabled={!canEdit}
                checked={getBool('hardcore', false)}
                onChange={(e) => setVal('hardcore', e.target.checked ? 'true' : 'false')}
                className="h-4 w-4 accent-[var(--accent)]"
              />
              <span className="font-medium text-[var(--text-primary)]">Hardcore Mode</span>
            </label>
          </div>
        </section>
      </div>

      {/* World & Performance */}
      <section className="surface-card space-y-4 p-5">
        <h3 className="text-[14.5px] font-semibold text-[var(--text-primary)]">
          World & Performance
        </h3>

        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
          <FormField
            label="World Folder (level-name)"
            disabled={!canEdit}
            className="font-mono-tabular"
            value={props['level-name'] ?? 'world'}
            onChange={(e) => setVal('level-name', e.target.value)}
          />
          <FormField
            label="World Seed (level-seed)"
            disabled={!canEdit}
            placeholder="Leave blank for random"
            className="font-mono-tabular"
            value={props['level-seed'] ?? ''}
            onChange={(e) => setVal('level-seed', e.target.value)}
          />
          <FormField
            label="World Type (level-type)"
            disabled={!canEdit}
            className="font-mono-tabular"
            value={props['level-type'] ?? 'default'}
            onChange={(e) => setVal('level-type', e.target.value)}
          />
          <FormField
            label="View Distance (chunks)"
            type="number"
            min={2}
            max={32}
            disabled={!canEdit}
            className="font-mono-tabular"
            value={props['view-distance'] ?? '10'}
            onChange={(e) => setVal('view-distance', e.target.value)}
          />
          <FormField
            label="Simulation Distance (chunks)"
            type="number"
            min={2}
            max={32}
            disabled={!canEdit}
            className="font-mono-tabular"
            value={props['simulation-distance'] ?? '8'}
            onChange={(e) => setVal('simulation-distance', e.target.value)}
          />
          <FormField
            label="Max Tick Time (ms)"
            type="number"
            min={-1}
            disabled={!canEdit}
            className="font-mono-tabular"
            value={props['max-tick-time'] ?? '60000'}
            onChange={(e) => setVal('max-tick-time', e.target.value)}
          />
        </div>

        <div className="flex items-start gap-2.5 rounded-[8px] bg-[var(--warn-tint)] px-3.5 py-2.5 text-[12px] text-[var(--warn-text)]">
          <AlertTriangle size={15} className="mt-0.5 shrink-0" aria-hidden="true" />
          <span>
            Modpack tip: For DeceasedCraft or Lost Cities packs, keep level-type as default so the built-in Lost Cities profile generates cities properly.
          </span>
        </div>

        {canEdit && (
          <div className="flex justify-end pt-1">
            <Button type="submit" variant="primary" loading={saving}>
              <Save size={14} aria-hidden="true" />
              <span>Save server.properties</span>
            </Button>
          </div>
        )}
      </section>
    </form>
  );
}

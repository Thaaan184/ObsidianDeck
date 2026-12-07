import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { Globe2, RotateCcw, Upload } from 'lucide-react';
import { Button } from './ui/Button';
import { Dialog } from './ui/Dialog';
import { FormField } from './ui/FormField';
import { ErrorState, LoadingSkeleton } from './ui/StateViews';
import { StatusBadge } from './ui/StatusBadge';
import { api, ApiError, formatBytes, type WorldInfoView } from '../lib/api';

interface ServerWorldPanelProps {
  serverId: string;
  serverName: string;
  canEdit: boolean;
  onWorldChanged: () => void;
}

const LEVEL_TYPES = [
  { value: 'minecraft:normal', label: 'Default (Normal)' },
  { value: 'minecraft:large_biomes', label: 'Large Biomes' },
  { value: 'minecraft:amplified', label: 'Amplified' },
  { value: 'minecraft:flat', label: 'Superflat' },
  { value: 'biomesoplenty', label: 'Biomes O Plenty (Modded)' },
];

export function ServerWorldPanel({
  serverId,
  serverName,
  canEdit,
  onWorldChanged,
}: ServerWorldPanelProps) {
  const [world, setWorld] = useState<WorldInfoView | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);

  const [seedInput, setSeedInput] = useState('');
  const [levelTypeInput, setLevelTypeInput] = useState('minecraft:normal');
  const [backupBeforeReset, setBackupBeforeReset] = useState(true);
  const [resetConfirmOpen, setResetConfirmOpen] = useState(false);
  const [resetting, setResetting] = useState(false);

  const [selectedFile, setSelectedFile] = useState<File | null>(null);
  const [backupBeforeUpload, setBackupBeforeUpload] = useState(true);
  const [uploading, setUploading] = useState(false);

  const loadWorld = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await api.getWorldInfo(serverId);
      setWorld(res.world);
      setSeedInput(res.world.seed);
      setLevelTypeInput(res.world.level_type || 'minecraft:normal');
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Unable to load world details.');
    } finally {
      setLoading(false);
    }
  }, [serverId]);

  useEffect(() => {
    void loadWorld();
  }, [loadWorld]);

  const handleConfirmReset = async () => {
    setNotice(null);
    setResetting(true);
    try {
      const res = await api.resetWorld(serverId, {
        seed: seedInput.trim(),
        level_type: levelTypeInput.trim() || undefined,
        create_backup_first: backupBeforeReset,
      });
      setResetConfirmOpen(false);
      setNotice({ tone: 'ok', text: res.message });
      onWorldChanged();
      await loadWorld();
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Failed to reset world.',
      });
    } finally {
      setResetting(false);
    }
  };

  const handleUploadWorld = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedFile) return;
    setNotice(null);
    setUploading(true);
    try {
      const res = await api.uploadWorldZip(serverId, selectedFile, backupBeforeUpload);
      setSelectedFile(null);
      setNotice({ tone: 'ok', text: res.message });
      onWorldChanged();
      await loadWorld();
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Failed uploading custom world.',
      });
    } finally {
      setUploading(false);
    }
  };

  if (loading) return <LoadingSkeleton label="Inspecting world state..." rows={4} />;
  if (error || !world) {
    return (
      <ErrorState
        title="Unable to load world manager"
        message={error ?? 'No world metadata.'}
        onRetry={loadWorld}
      />
    );
  }

  return (
    <div className="space-y-6">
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

      {/* Current World Summary */}
      <section className="surface-card p-5 sm:p-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <Globe2 size={16} className="text-[var(--accent-text)]" aria-hidden="true" />
            <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
              Active World: <span className="font-mono-tabular">{world.level_name}</span>
            </h2>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <StatusBadge
              tone={world.world_exists ? 'ok' : 'neutral'}
              label={world.world_exists ? 'Generated' : 'Pending Start'}
            />
            <span className="font-mono-tabular text-[12.5px] text-[var(--text-muted)]">
              {formatBytes(world.world_size_bytes)}
            </span>
          </div>
        </div>
        <div className="mt-3 flex flex-wrap gap-x-6 gap-y-1 text-[13px] text-[var(--text-muted)]">
          <span>
            Seed:{' '}
            <code className="font-mono-tabular text-[var(--text-primary)]">
              {world.seed ? world.seed : 'Random on next generation'}
            </code>
          </span>
          <span>
            Level Type:{' '}
            <code className="font-mono-tabular text-[var(--text-primary)]">{world.level_type}</code>
          </span>
          <span>
            Dimensions:{' '}
            <span className="text-[var(--text-primary)]">
              Overworld{world.nether_exists ? ', Nether' : ''}{world.end_exists ? ', The End' : ''}
            </span>
          </span>
        </div>
      </section>

      <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
        {/* Reset / New Seed */}
        <section className="surface-card p-5 sm:p-6">
          <div className="flex items-center gap-2">
            <RotateCcw size={16} className="text-[var(--accent-text)]" aria-hidden="true" />
            <h3 className="text-[15px] font-semibold text-[var(--text-primary)]">
              Reset World / Ganti Seed
            </h3>
          </div>
          <p className="mt-1 text-[13px] text-[var(--text-muted)]">
            Stops {serverName}, deletes <code className="font-mono-tabular">{world.level_name}</code>, <code className="font-mono-tabular">{world.level_name}_nether</code>, and <code className="font-mono-tabular">{world.level_name}_the_end</code>, and sets a new seed in <code className="font-mono-tabular">server.properties</code>.
          </p>

          <div className="mt-4 space-y-4">
            <FormField
              label="World Seed (kosongkan untuk random)"
              placeholder="-1234567890 atau text seed"
              disabled={!canEdit}
              className="font-mono-tabular"
              value={seedInput}
              onChange={(e) => setSeedInput(e.target.value)}
            />

            <div>
              <label
                htmlFor="world-level-type"
                className="block pb-1.5 text-[13px] font-[550] text-[var(--text-primary)]"
              >
                Level Type
              </label>
              <select
                id="world-level-type"
                disabled={!canEdit}
                value={levelTypeInput}
                onChange={(e) => setLevelTypeInput(e.target.value)}
                className="min-h-[44px] sm:min-h-[38px] w-full rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[13px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
              >
                {LEVEL_TYPES.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {opt.label}
                  </option>
                ))}
              </select>
            </div>

            <label className="flex items-center gap-2.5 text-[13px] text-[var(--text-primary)]">
              <input
                type="checkbox"
                disabled={!canEdit}
                checked={backupBeforeReset}
                onChange={(e) => setBackupBeforeReset(e.target.checked)}
                className="h-4 w-4 rounded accent-[var(--accent)]"
              />
              <span>Create automatic backup snapshot before resetting</span>
            </label>

            <div className="flex justify-end">
              <Button
                variant="danger"
                disabled={!canEdit}
                onClick={() => setResetConfirmOpen(true)}
              >
                <RotateCcw size={14} aria-hidden="true" />
                <span>Reset world</span>
              </Button>
            </div>
          </div>
        </section>

        {/* Upload Custom World Zip */}
        <section className="surface-card p-5 sm:p-6">
          <div className="flex items-center gap-2">
            <Upload size={16} className="text-[var(--accent-text)]" aria-hidden="true" />
            <h3 className="text-[15px] font-semibold text-[var(--text-primary)]">
              Upload Custom World (.zip)
            </h3>
          </div>
          <p className="mt-1 text-[13px] text-[var(--text-muted)]">
            Supports zips with <code className="font-mono-tabular">level.dat</code> at root, inside a single world folder, or multi-dimension (<code className="font-mono-tabular">world/</code>, <code className="font-mono-tabular">world_nether/</code>, <code className="font-mono-tabular">world_the_end/</code>).
          </p>

          <form onSubmit={handleUploadWorld} className="mt-4 space-y-4">
            <div>
              <label
                htmlFor="world-zip-file"
                className="block pb-1.5 text-[13px] font-[550] text-[var(--text-primary)]"
              >
                World Archive (.zip)
              </label>
              <input
                id="world-zip-file"
                type="file"
                accept=".zip,application/zip"
                disabled={!canEdit || uploading}
                onChange={(e) => setSelectedFile(e.target.files?.[0] ?? null)}
                className="block w-full text-[13px] text-[var(--text-muted)] file:mr-3 file:rounded-[8px] file:border-0 file:bg-[var(--bg-elevated)] file:px-3 file:py-2 file:text-[12.5px] file:font-medium file:text-[var(--text-primary)] hover:file:bg-[var(--bg-hover)]"
              />
            </div>

            <label className="flex items-center gap-2.5 text-[13px] text-[var(--text-primary)]">
              <input
                type="checkbox"
                disabled={!canEdit || uploading}
                checked={backupBeforeUpload}
                onChange={(e) => setBackupBeforeUpload(e.target.checked)}
                className="h-4 w-4 rounded accent-[var(--accent)]"
              />
              <span>Create automatic backup snapshot before replacing</span>
            </label>

            <div className="flex justify-end">
              <Button
                type="submit"
                variant="primary"
                disabled={!canEdit || !selectedFile}
                loading={uploading}
              >
                <Upload size={14} aria-hidden="true" />
                <span>Upload & replace world</span>
              </Button>
            </div>
          </form>
        </section>
      </div>

      <Dialog
        open={resetConfirmOpen}
        onClose={() => !resetting && setResetConfirmOpen(false)}
        title={`Reset "${world.level_name}" on ${serverName}?`}
        description={
          backupBeforeReset
            ? 'A snapshot will be saved in Backups first, then the server will stop and active world folders will be wiped for fresh generation.'
            : 'The server will stop and active world folders will be permanently deleted without creating a backup.'
        }
      >
        <div className="mt-4 flex justify-end gap-2">
          <Button variant="secondary" disabled={resetting} onClick={() => setResetConfirmOpen(false)}>
            Cancel
          </Button>
          <Button variant="danger" loading={resetting} onClick={handleConfirmReset}>
            Confirm World Reset
          </Button>
        </div>
      </Dialog>
    </div>
  );
}

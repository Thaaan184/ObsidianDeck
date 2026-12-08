import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { Archive, Clock, Cloud, Download, Plus, RotateCcw, Trash2, X } from 'lucide-react';
import { Button } from './ui/Button';
import { Dialog } from './ui/Dialog';
import { FormField } from './ui/FormField';
import { SegmentedTabs } from './ui/SegmentedTabs';
import { ErrorState, LoadingSkeleton } from './ui/StateViews';
import { StatusBadge } from './ui/StatusBadge';
import {
  api,
  ApiError,
  formatBytes,
  type BackupRecordItem,
  type BackupScheduleItem,
} from '../lib/api';
import { formatPanelDateTime, formatTimezoneBadge, DEFAULT_TIMEZONE } from '../lib/time';

interface ServerBackupsPanelProps {
  serverId: string;
  serverName: string;
  timezone?: string;
  onRestored: () => void;
}

export function ServerBackupsPanel({
  serverId,
  serverName,
  timezone = DEFAULT_TIMEZONE,
  onRestored,
}: ServerBackupsPanelProps) {
  const [backups, setBackups] = useState<BackupRecordItem[]>([]);
  const [schedule, setSchedule] = useState<BackupScheduleItem | null>(null);
  const [s3Configured, setS3Configured] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);

  const [snapshotName, setSnapshotName] = useState('');
  const [uploadS3, setUploadS3] = useState(false);
  const [creating, setCreating] = useState(false);

  const [schedEnabled, setSchedEnabled] = useState(false);
  const [schedMode, setSchedMode] = useState<'daily' | 'interval'>('daily');
  const [schedTimes, setSchedTimes] = useState<string[]>(['03:00']);
  const [newTimeSlot, setNewTimeSlot] = useState('03:00');
  const [schedInterval, setSchedInterval] = useState(1440);
  const [schedRetention, setSchedRetention] = useState(5);
  const [schedUploadS3, setSchedUploadS3] = useState(false);
  const [savingSched, setSavingSched] = useState(false);

  const [restoreTarget, setRestoreTarget] = useState<BackupRecordItem | null>(null);
  const [restoring, setRestoring] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<BackupRecordItem | null>(null);
  const [deleting, setDeleting] = useState(false);

  const loadData = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await api.listBackups(serverId);
      setBackups(res.backups);
      setSchedule(res.schedule);
      setS3Configured(res.s3_configured);
      setSchedEnabled(res.schedule.enabled);
      setSchedMode(res.schedule.schedule_mode === 'interval' ? 'interval' : 'daily');
      setSchedTimes(
        res.schedule.schedule_times && res.schedule.schedule_times.length > 0
          ? res.schedule.schedule_times
          : ['03:00'],
      );
      setSchedInterval(res.schedule.interval_minutes || 1440);
      setSchedRetention(res.schedule.retention_count);
      setSchedUploadS3(res.schedule.upload_to_s3);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Unable to load server backups.');
    } finally {
      setLoading(false);
    }
  }, [serverId]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  const handleCreate = async (e: FormEvent) => {
    e.preventDefault();
    setNotice(null);
    setCreating(true);
    try {
      const res = await api.createBackup(serverId, {
        name: snapshotName.trim() || undefined,
        upload_to_s3: uploadS3 && s3Configured,
      });
      setSnapshotName('');
      setNotice({
        tone: 'ok',
        text: `Backup "${res.backup.name}" (${formatBytes(res.backup.size_bytes)}) created cleanly.`,
      });
      await loadData();
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Backup creation failed.',
      });
    } finally {
      setCreating(false);
    }
  };

  const handleAddTimeSlot = () => {
    const clean = newTimeSlot.trim();
    if (!/^\d{2}:\d{2}$/.test(clean)) return;
    if (schedTimes.includes(clean)) return;
    if (schedTimes.length >= 12) return;
    setSchedTimes((prev) => [...prev, clean].sort());
  };

  const handleRemoveTimeSlot = (slot: string) => {
    if (schedTimes.length <= 1) return;
    setSchedTimes((prev) => prev.filter((t) => t !== slot));
  };

  const handleSaveSchedule = async (e: FormEvent) => {
    e.preventDefault();
    setNotice(null);
    setSavingSched(true);
    try {
      const res = await api.updateBackupSchedule(serverId, {
        enabled: schedEnabled,
        interval_minutes: schedInterval,
        retention_count: schedRetention,
        upload_to_s3: schedUploadS3 && s3Configured,
        schedule_mode: schedMode,
        schedule_times: schedTimes,
      });
      setSchedule(res.schedule);
      const activeTz = res.schedule.timezone || timezone;
      setNotice({
        tone: 'ok',
        text: res.schedule.enabled
          ? res.schedule.schedule_mode === 'daily'
            ? `Automatic backups enabled at ${res.schedule.schedule_times.join(', ')} (${formatTimezoneBadge(activeTz)}, keep ${res.schedule.retention_count}).`
            : `Automatic backups enabled every ${res.schedule.interval_minutes} minutes (keep ${res.schedule.retention_count}).`
          : 'Automatic backup schedule paused.',
      });
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Unable to save backup schedule.',
      });
    } finally {
      setSavingSched(false);
    }
  };

  const handleConfirmRestore = async () => {
    if (!restoreTarget) return;
    setNotice(null);
    setRestoring(true);
    try {
      const res = await api.restoreBackup(serverId, restoreTarget.id);
      setRestoreTarget(null);
      setNotice({ tone: 'ok', text: res.message });
      onRestored();
      await loadData();
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Restore failed.',
      });
    } finally {
      setRestoring(false);
    }
  };

  const handleConfirmDelete = async () => {
    if (!deleteTarget) return;
    setNotice(null);
    setDeleting(true);
    try {
      await api.deleteBackup(serverId, deleteTarget.id);
      setDeleteTarget(null);
      setNotice({ tone: 'ok', text: 'Backup archive deleted.' });
      await loadData();
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Delete failed.',
      });
    } finally {
      setDeleting(false);
    }
  };

  if (loading) return <LoadingSkeleton label="Loading backups..." rows={5} />;
  if (error) return <ErrorState title="Unable to load backups" message={error} onRetry={loadData} />;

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

      <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
        {/* Manual Zstd Snapshot */}
        <section className="surface-card p-5 sm:p-6">
          <div className="flex items-center gap-2">
            <Archive size={16} className="text-[var(--accent-text)]" aria-hidden="true" />
            <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
              Create Streaming Snapshot
            </h2>
          </div>
          <p className="mt-1 text-[13px] text-[var(--text-muted)]">
            Compresses world data, mods, and configs into a streaming <code className="font-mono-tabular">.tar.zst</code> archive while flushing live chunks safely.
          </p>

          <form onSubmit={handleCreate} className="mt-4 space-y-4">
            <FormField
              label="Snapshot label (optional)"
              placeholder="Pre-raid checkpoint"
              value={snapshotName}
              onChange={(e) => setSnapshotName(e.target.value)}
            />

            <label className="flex items-start gap-2.5 text-[13px] text-[var(--text-primary)]">
              <input
                type="checkbox"
                checked={uploadS3}
                disabled={!s3Configured}
                onChange={(e) => setUploadS3(e.target.checked)}
                className="mt-0.5 h-4 w-4 rounded accent-[var(--accent)]"
              />
              <span>
                Mirror archive to S3 / Cloudflare R2
                {!s3Configured && (
                  <span className="block text-[12px] text-[var(--text-muted)]">
                    Configure S3 credentials in Settings to enable offsite upload.
                  </span>
                )}
              </span>
            </label>

            <div className="flex justify-end">
              <Button type="submit" variant="primary" loading={creating}>
                Create backup now
              </Button>
            </div>
          </form>
        </section>

        {/* Automated Schedule */}
        <section className="surface-card p-5 sm:p-6">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <Clock size={16} className="text-[var(--accent-text)]" aria-hidden="true" />
              <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
                Automated Backup Schedule
              </h2>
            </div>
            <StatusBadge
              tone={schedEnabled ? 'ok' : 'neutral'}
              label={schedEnabled ? 'Active' : 'Paused'}
            />
          </div>
          <p className="mt-1 text-[13px] text-[var(--text-muted)]">
            Defaults to 1x every 24h (03:00 in <span className="font-mono-tabular">{formatTimezoneBadge(timezone)}</span>). Pick specific daily times or a fixed minute interval.
          </p>

          <form onSubmit={handleSaveSchedule} className="mt-4 space-y-4">
            <label className="flex items-center gap-2.5 text-[13px] font-medium text-[var(--text-primary)]">
              <input
                type="checkbox"
                checked={schedEnabled}
                onChange={(e) => setSchedEnabled(e.target.checked)}
                className="h-4 w-4 rounded accent-[var(--accent)]"
              />
              <span>Enable automatic backup scheduler</span>
            </label>

            <SegmentedTabs
              ariaLabel="Backup schedule mode"
              value={schedMode}
              onChange={setSchedMode}
              items={[
                { id: 'daily', label: 'Daily Times' },
                { id: 'interval', label: 'Interval (Minutes)' },
              ]}
            />

            {schedMode === 'daily' ? (
              <div className="space-y-3 rounded-[10px] bg-[var(--bg-elevated)] p-3.5 shadow-[inset_0_0_0_1px_var(--ring-subtle)]">
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="mr-1 text-[11.5px] font-medium text-[var(--text-muted)]">
                    Presets:
                  </span>
                  <button
                    type="button"
                    onClick={() => setSchedTimes(['03:00'])}
                    className="rounded-[6px] bg-[var(--bg-surface)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:shadow-[inset_0_0_0_1px_var(--ring-hover)]"
                  >
                    1x / 24h (03:00)
                  </button>
                  <button
                    type="button"
                    onClick={() => setSchedTimes(['03:00', '15:00'])}
                    className="rounded-[6px] bg-[var(--bg-surface)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:shadow-[inset_0_0_0_1px_var(--ring-hover)]"
                  >
                    2x / 24h (03:00 &amp; 15:00)
                  </button>
                  <button
                    type="button"
                    onClick={() => setSchedTimes(['00:00', '06:00', '12:00', '18:00'])}
                    className="rounded-[6px] bg-[var(--bg-surface)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:shadow-[inset_0_0_0_1px_var(--ring-hover)]"
                  >
                    4x / 24h (every 6h)
                  </button>
                </div>

                <div className="flex flex-wrap items-end gap-2">
                  <div>
                    <label
                      htmlFor="backup-time-picker"
                      className="block pb-1 text-[12px] font-medium text-[var(--text-muted)]"
                    >
                      Select Time ({formatTimezoneBadge(timezone)})
                    </label>
                    <input
                      id="backup-time-picker"
                      type="time"
                      value={newTimeSlot}
                      onChange={(e) => setNewTimeSlot(e.target.value)}
                      className="font-mono-tabular min-h-[36px] rounded-[8px] bg-[var(--bg-surface)] px-2.5 text-[13px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:outline-none"
                    />
                  </div>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={schedTimes.length >= 12}
                    onClick={handleAddTimeSlot}
                  >
                    <Plus size={13} aria-hidden="true" />
                    <span>Add time</span>
                  </Button>
                </div>

                <div className="flex flex-wrap gap-2">
                  {schedTimes.map((slot) => (
                    <span
                      key={slot}
                      className="inline-flex items-center gap-1.5 rounded-full bg-[var(--accent-tint)] px-3 py-1 font-mono-tabular text-[12px] font-semibold text-[var(--accent-text)]"
                    >
                      <span>{slot}</span>
                      {schedTimes.length > 1 && (
                        <button
                          type="button"
                          aria-label={`Remove time ${slot}`}
                          onClick={() => handleRemoveTimeSlot(slot)}
                          className="rounded-full p-0.5 hover:bg-black/15"
                        >
                          <X size={12} aria-hidden="true" />
                        </button>
                      )}
                    </span>
                  ))}
                </div>
              </div>
            ) : (
              <div className="space-y-2">
                <FormField
                  label="Interval (minutes — default 1440 = 24 hours)"
                  type="number"
                  min={15}
                  max={10080}
                  className="font-mono-tabular"
                  value={schedInterval}
                  onChange={(e) => setSchedInterval(Number.parseInt(e.target.value || '1440', 10))}
                />
                <div className="flex flex-wrap gap-1.5">
                  {[
                    { label: '6 hours', mins: 360 },
                    { label: '12 hours', mins: 720 },
                    { label: '24 hours', mins: 1440 },
                  ].map((opt) => (
                    <button
                      key={opt.mins}
                      type="button"
                      onClick={() => setSchedInterval(opt.mins)}
                      className={`rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium ${
                        schedInterval === opt.mins
                          ? 'bg-[var(--accent-tint)] text-[var(--accent-text)]'
                          : 'bg-[var(--bg-elevated)] text-[var(--text-muted)]'
                      }`}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </div>
            )}

            <FormField
              label="Keep last N backups"
              type="number"
              min={1}
              max={100}
              className="font-mono-tabular"
              value={schedRetention}
              onChange={(e) => setSchedRetention(Number.parseInt(e.target.value || '5', 10))}
            />

            <label className="flex items-center gap-2.5 text-[13px] text-[var(--text-primary)]">
              <input
                type="checkbox"
                checked={schedUploadS3}
                disabled={!s3Configured}
                onChange={(e) => setSchedUploadS3(e.target.checked)}
                className="h-4 w-4 rounded accent-[var(--accent)]"
              />
              <span>Upload scheduled snapshots to S3</span>
            </label>

            {schedule?.next_run_at && (
              <p className="text-[12px] text-[var(--text-muted)]">
                Next run:{' '}
                <span className="font-mono-tabular text-[var(--text-primary)]">
                  {formatPanelDateTime(schedule.next_run_at, timezone)}
                </span>
              </p>
            )}
            {schedule?.last_error && (
              <p className="text-[12px] text-[var(--danger-text)]">
                Last error: {schedule.last_error}
              </p>
            )}

            <div className="flex justify-end">
              <Button type="submit" variant="secondary" loading={savingSched}>
                Save schedule
              </Button>
            </div>
          </form>
        </section>
      </div>

      {/* Stored Archives */}
      <section className="surface-card p-5 sm:p-6">
        <div className="flex items-center justify-between gap-2">
          <h3 className="text-[15px] font-semibold text-[var(--text-primary)]">
            Backup Archives ({backups.length})
          </h3>
        </div>

        {backups.length === 0 ? (
          <p className="mt-4 text-[13px] text-[var(--text-muted)]">
            No snapshots created yet for {serverName}. Create your first <code className="font-mono-tabular">.tar.zst</code> snapshot above.
          </p>
        ) : (
          <div className="mt-4 divide-y divide-[var(--border-subtle)]">
            {backups.map((b) => (
              <div
                key={b.id}
                className="flex flex-col gap-3 py-3.5 sm:flex-row sm:items-center sm:justify-between"
              >
                <div className="min-w-0 space-y-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium text-[14px] text-[var(--text-primary)]">
                      {b.name}
                    </span>
                    <StatusBadge
                      tone={b.storage_backend === 's3' ? 'ok' : 'neutral'}
                      label={b.storage_backend === 's3' ? 'S3 + Local' : 'Local'}
                    />
                  </div>
                  <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[12px] text-[var(--text-muted)]">
                    <span className="font-mono-tabular">{b.file_name}</span>
                    <span>{formatBytes(b.size_bytes)}</span>
                    <span className="font-mono-tabular">sha256:{b.sha256.slice(0, 12)}</span>
                    <span>{formatPanelDateTime(b.created_at, timezone)}</span>
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-2 shrink-0">
                  <a
                    href={api.downloadBackupUrl(serverId, b.id)}
                    className="inline-flex min-h-[34px] items-center gap-1.5 rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[12.5px] font-medium text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:bg-[var(--bg-hover)]"
                  >
                    <Download size={13} aria-hidden="true" />
                    <span>Download</span>
                  </a>
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => setRestoreTarget(b)}
                  >
                    <RotateCcw size={13} aria-hidden="true" />
                    <span>Restore</span>
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    aria-label={`Delete backup ${b.name}`}
                    onClick={() => setDeleteTarget(b)}
                  >
                    <Trash2 size={14} className="text-[var(--danger-text)]" aria-hidden="true" />
                  </Button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      <Dialog
        open={restoreTarget !== null}
        onClose={() => !restoring && setRestoreTarget(null)}
        title={`Restore "${restoreTarget?.name ?? ''}"?`}
        description="Restoring stops the running server container, replaces world/, world_nether/, and world_the_end/ cleanly, and extracts files from this archive."
      >
        <div className="mt-4 flex justify-end gap-2">
          <Button variant="secondary" disabled={restoring} onClick={() => setRestoreTarget(null)}>
            Cancel
          </Button>
          <Button variant="primary" loading={restoring} onClick={handleConfirmRestore}>
            <Cloud size={14} aria-hidden="true" />
            <span>Confirm Restore</span>
          </Button>
        </div>
      </Dialog>

      <Dialog
        open={deleteTarget !== null}
        onClose={() => !deleting && setDeleteTarget(null)}
        title={`Delete "${deleteTarget?.name ?? ''}"?`}
        description="This permanently removes the backup archive from disk and configured S3 storage."
      >
        <div className="mt-4 flex justify-end gap-2">
          <Button variant="secondary" disabled={deleting} onClick={() => setDeleteTarget(null)}>
            Cancel
          </Button>
          <Button variant="danger" loading={deleting} onClick={handleConfirmDelete}>
            Delete archive
          </Button>
        </div>
      </Dialog>
    </div>
  );
}

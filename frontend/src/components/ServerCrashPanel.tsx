import { useCallback, useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, ExternalLink, RefreshCw, Share2 } from 'lucide-react';
import { Button } from './ui/Button';
import { CopyButton } from './ui/CopyButton';
import { ErrorState, LoadingSkeleton } from './ui/StateViews';
import { StatusBadge } from './ui/StatusBadge';
import { api, ApiError, formatBytes, type CrashAnalysisResult, type MclogsUploadResult } from '../lib/api';
import { DEFAULT_TIMEZONE, formatPanelDateTime } from '../lib/time';

interface ServerCrashPanelProps {
  serverId: string;
  timezone?: string;
}

export function ServerCrashPanel({
  serverId,
  timezone = DEFAULT_TIMEZONE,
}: ServerCrashPanelProps) {
  const [analysis, setAnalysis] = useState<CrashAnalysisResult | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [sharing, setSharing] = useState(false);
  const [uploadResult, setUploadResult] = useState<MclogsUploadResult | null>(null);
  const [shareError, setShareError] = useState<string | null>(null);

  const runScan = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await api.analyzeCrash(serverId);
      setAnalysis(res.analysis);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Unable to scan server logs.');
    } finally {
      setLoading(false);
    }
  }, [serverId]);

  useEffect(() => {
    void runScan();
  }, [runScan]);

  const handleShareMclogs = async () => {
    setSharing(true);
    setShareError(null);
    try {
      const res = await api.shareCrashToMclogs(serverId, analysis?.shareable_log_preview);
      setUploadResult(res.upload);
    } catch (err) {
      setShareError(err instanceof ApiError ? err.message : 'Failed uploading log to mclo.gs.');
    } finally {
      setSharing(false);
    }
  };

  if (loading) return <LoadingSkeleton label="Analyzing crash artifacts..." rows={5} />;
  if (error || !analysis) {
    return (
      <ErrorState
        title="Unable to inspect server logs"
        message={error ?? 'No crash data.'}
        onRetry={runScan}
      />
    );
  }

  return (
    <div className="space-y-6">
      {/* Header & 1-click mclo.gs share */}
      <section className="surface-card flex flex-col gap-4 p-5 sm:flex-row sm:items-center sm:justify-between sm:p-6">
        <div className="space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
              Crash & Log Diagnostics
            </h2>
            <StatusBadge
              tone={analysis.diagnoses.length > 0 ? 'warn' : 'ok'}
              label={
                analysis.diagnoses.length > 0
                  ? `${analysis.diagnoses.length} Finding${analysis.diagnoses.length > 1 ? 's' : ''}`
                  : 'Healthy'
              }
            />
            {analysis.oom_killed && <StatusBadge tone="danger" label="OOMKilled" />}
            {analysis.exit_code !== null && analysis.exit_code !== 0 && (
              <StatusBadge tone="danger" label={`Exit ${analysis.exit_code}`} />
            )}
          </div>
          <p className="text-[13px] text-[var(--text-muted)]">
            Automatically detects OOM kills, Java mismatches, mod dependency errors, and port conflicts while redacting IPs and secrets before sharing.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2 shrink-0">
          <Button variant="secondary" size="sm" onClick={() => void runScan()}>
            <RefreshCw size={13} aria-hidden="true" />
            <span>Re-scan</span>
          </Button>
          <Button
            variant="primary"
            size="sm"
            loading={sharing}
            disabled={!analysis.shareable_log_preview.trim()}
            onClick={() => void handleShareMclogs()}
          >
            <Share2 size={13} aria-hidden="true" />
            <span>1-Click mclo.gs Upload</span>
          </Button>
        </div>
      </section>

      {shareError && (
        <div role="alert" className="rounded-[10px] bg-[var(--danger-tint)] px-4 py-3 text-[13px] text-[var(--danger-text)]">
          {shareError}
        </div>
      )}

      {uploadResult && (
        <div className="surface-card flex flex-col gap-3 p-4 sm:flex-row sm:items-center sm:justify-between">
          <div>
            <p className="text-[13px] font-semibold text-[var(--text-primary)]">
              Sanitized log uploaded to mclo.gs
            </p>
            <a
              href={uploadResult.url}
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1 font-mono-tabular text-[13px] text-[var(--accent-text)] hover:underline"
            >
              <span>{uploadResult.url}</span>
              <ExternalLink size={12} aria-hidden="true" />
            </a>
          </div>
          <CopyButton value={uploadResult.url} label="Copy mclo.gs link" />
        </div>
      )}

      {/* Findings */}
      <section className="space-y-3">
        {analysis.diagnoses.length === 0 ? (
          <div className="surface-card flex items-start gap-3 p-5">
            <CheckCircle2 size={18} className="mt-0.5 text-[var(--accent-text)] shrink-0" aria-hidden="true" />
            <div>
              <p className="text-[14px] font-medium text-[var(--text-primary)]">
                No known crash signatures detected
              </p>
              <p className="mt-0.5 text-[13px] text-[var(--text-muted)]">
                Scanned <code className="font-mono-tabular">logs/latest.log</code> and <code className="font-mono-tabular">crash-reports/</code>. You can still upload the sanitized log tail via mclo.gs for community debugging.
              </p>
            </div>
          </div>
        ) : (
          analysis.diagnoses.map((d) => (
            <article key={d.code} className="surface-card space-y-2 p-5">
              <div className="flex flex-wrap items-center gap-2">
                <AlertTriangle
                  size={15}
                  className={d.severity === 'critical' ? 'text-[var(--danger-text)]' : 'text-[var(--accent-text)]'}
                  aria-hidden="true"
                />
                <h3 className="text-[14.5px] font-semibold text-[var(--text-primary)]">{d.title}</h3>
                <StatusBadge
                  tone={d.severity === 'critical' ? 'danger' : 'warn'}
                  label={d.code}
                />
              </div>
              <p className="text-[13px] text-[var(--text-muted)]">{d.summary}</p>
              {d.evidence_line && (
                <pre className="font-mono-tabular overflow-x-auto overscroll-x-contain rounded-[8px] bg-[var(--bg-elevated)] p-2.5 text-[12px] text-[var(--text-primary)]">
                  {d.evidence_line}
                </pre>
              )}
              <p className="text-[13px] text-[var(--text-primary)]">
                <span className="font-semibold">Fix:</span> {d.recommendation}
              </p>
            </article>
          ))
        )}
      </section>

      {/* Crash Reports List */}
      {analysis.crash_reports.length > 0 && (
        <section className="surface-card p-5 sm:p-6">
          <h3 className="text-[15px] font-semibold text-[var(--text-primary)]">
            Crash Reports ({analysis.crash_reports.length})
          </h3>
          <div className="mt-3 space-y-3">
            {analysis.crash_reports.map((r) => (
              <details key={r.file_name} className="rounded-[10px] bg-[var(--bg-elevated)] p-3.5">
                <summary className="cursor-pointer list-none flex flex-wrap items-center justify-between gap-2 text-[13px] font-medium text-[var(--text-primary)]">
                  <span className="font-mono-tabular">{r.file_name}</span>
                  <span className="text-[12px] text-[var(--text-muted)]">
                    {formatBytes(r.size_bytes)} · {formatPanelDateTime(r.modified_at, timezone)}
                  </span>
                </summary>
                <pre className="font-mono-tabular mt-3 max-h-[260px] overflow-auto overscroll-contain whitespace-pre-wrap text-[12px] text-[var(--text-muted)]">
                  {r.excerpt}
                </pre>
              </details>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}

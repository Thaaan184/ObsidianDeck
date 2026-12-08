import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { Button } from './ui/Button';
import { Dialog } from './ui/Dialog';
import { FormField } from './ui/FormField';
import {
  api,
  ApiError,
  resolveJavaAddress,
  type JvmPreset,
  type PublicNetworkEndpoints,
  type ServerSoftware,
  type ServerSummary,
  type SoftwareCatalog,
} from '../lib/api';

interface CreateServerDialogProps {
  open: boolean;
  existingPorts: number[];
  networkEndpoints: PublicNetworkEndpoints | null;
  onClose: () => void;
  onCreated: (server: ServerSummary) => void;
}

const SOFTWARE_OPTIONS: { id: ServerSoftware; name: string; tag: string; readyNow: boolean }[] = [
  { id: 'paper', name: 'Paper', tag: 'Plugins', readyNow: true },
  { id: 'purpur', name: 'Purpur', tag: 'Plugins+', readyNow: true },
  { id: 'fabric', name: 'Fabric', tag: 'Mods', readyNow: true },
  { id: 'vanilla', name: 'Vanilla', tag: 'Official', readyNow: true },
  { id: 'folia', name: 'Folia', tag: 'Multithread', readyNow: true },
  { id: 'velocity', name: 'Velocity', tag: 'Proxy', readyNow: true },
  { id: 'forge', name: 'Forge', tag: 'Mods', readyNow: true },
  { id: 'neoforge', name: 'NeoForge', tag: 'Mods', readyNow: true },
];

export function CreateServerDialog({
  open,
  existingPorts,
  networkEndpoints,
  onClose,
  onCreated,
}: CreateServerDialogProps) {
  const suggestedPort = useMemo(() => {
    let candidate = 25565;
    const used = new Set(existingPorts);
    while (used.has(candidate) && candidate < 65535) candidate += 1;
    return candidate;
  }, [existingPorts]);

  const [name, setName] = useState('');
  const [software, setSoftware] = useState<ServerSoftware>('paper');
  const [catalog, setCatalog] = useState<SoftwareCatalog | null>(null);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [catalogError, setCatalogError] = useState<string | null>(null);

  const [mcVersion, setMcVersion] = useState('');
  const [memoryMb, setMemoryMb] = useState(2048);
  const [port, setPort] = useState(25565);
  const [customPublicAddress, setCustomPublicAddress] = useState('');
  const [jvmPreset, setJvmPreset] = useState<JvmPreset>('aikar');
  const [eulaAccepted, setEulaAccepted] = useState(true);
  const [startAfterCreate, setStartAfterCreate] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setPort(suggestedPort);
    setCustomPublicAddress('');
    setError(null);
  }, [open, suggestedPort]);

  useEffect(() => {
    if (!open) return;
    let active = true;
    setCatalogLoading(true);
    setCatalogError(null);
    api
      .serverCatalog(software)
      .then((res) => {
        if (!active) return;
        setCatalog(res.catalog);
        const firstStable = res.catalog.versions.find((v) => v.stable) ?? res.catalog.versions[0];
        setMcVersion(firstStable?.version ?? '');
      })
      .catch((err) => {
        if (!active) return;
        setCatalog(null);
        setCatalogError(err instanceof ApiError ? err.message : 'Unable to fetch version catalog.');
      })
      .finally(() => {
        if (active) setCatalogLoading(false);
      });
    return () => {
      active = false;
    };
  }, [open, software]);

  const selectedVersionMeta = catalog?.versions.find((v) => v.version === mcVersion);
  const recommendedJava = selectedVersionMeta?.recommended_java ?? 21;
  const headroomMb = Math.max(512, Math.ceil(memoryMb * 0.2));
  const containerLimitMb = memoryMb + headroomMb;
  const selectedSoftwareMeta = SOFTWARE_OPTIONS.find((s) => s.id === software);
  const previewPlayerAddress = resolveJavaAddress(
    { port, public_address: customPublicAddress.trim() || null },
    networkEndpoints,
  );

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!eulaAccepted) {
      setError('Accept the Minecraft EULA to create a server.');
      return;
    }
    setSubmitting(true);
    try {
      const res = await api.createServer({
        name: name.trim(),
        software,
        mc_version: mcVersion,
        memory_mb: memoryMb,
        port,
        public_address: customPublicAddress.trim() || undefined,
        jvm_preset: jvmPreset,
        java_version: recommendedJava,
        eula_accepted: eulaAccepted,
        start_after_create: startAfterCreate,
      });
      setName('');
      setCustomPublicAddress('');
      onCreated(res.server);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Failed to create Minecraft server.');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Provision Minecraft server"
      description="Downloads the verified server build, configures Java & memory limits, and sets up isolated storage."
      maxWidthClass="wide"
    >
      <form onSubmit={handleSubmit} className="space-y-4">
        <div className="space-y-1.5">
          <span className="block text-[13px] font-[550] text-[var(--text-primary)]">
            Server software
          </span>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            {SOFTWARE_OPTIONS.map((opt) => {
              const active = software === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => setSoftware(opt.id)}
                  className={`flex flex-col items-start rounded-[9px] px-3 py-2 text-left transition-[box-shadow,background-color] duration-150 ${
                    active
                      ? 'bg-[var(--accent-tint)] text-[var(--text-primary)] shadow-[inset_0_0_0_1.5px_var(--accent)]'
                      : 'bg-[var(--bg-elevated)] text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:text-[var(--text-primary)]'
                  }`}
                >
                  <span className="text-[13px] font-semibold text-[var(--text-primary)]">
                    {opt.name}
                  </span>
                  <span className="text-[11px]">{opt.tag}</span>
                </button>
              );
            })}
          </div>
          {catalog?.note && (
            <p className="text-[12px] text-[var(--warn-text)]">{catalog.note}</p>
          )}
        </div>

        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <FormField
            label="Server name"
            required
            minLength={2}
            maxLength={48}
            placeholder="Survival SMP"
            value={name}
            onChange={(e) => setName(e.target.value)}
          />

          <div className="space-y-1.5">
            <div className="flex items-center justify-between">
              <label htmlFor="mc-version-select" className="text-[13px] font-[550] text-[var(--text-primary)]">
                Version
              </label>
              <span className="font-mono-tabular rounded bg-[var(--bg-elevated)] px-1.5 py-0.5 text-[11px] text-[var(--accent-text)]">
                Java {recommendedJava}
              </span>
            </div>
            {catalogLoading ? (
              <div className="h-[38px] animate-pulse rounded-[8px] bg-[var(--bg-elevated)]" />
            ) : catalogError ? (
              <p className="text-[12px] text-[var(--danger-text)]">{catalogError}</p>
            ) : (
              <select
                id="mc-version-select"
                value={mcVersion}
                onChange={(e) => setMcVersion(e.target.value)}
                className="w-full min-h-[44px] sm:min-h-[38px] rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[14px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
              >
                {(catalog?.versions ?? []).map((v) => (
                  <option key={v.version} value={v.version}>
                    {v.version} {v.stable ? '' : '(Snapshot)'}
                  </option>
                ))}
              </select>
            )}
          </div>
        </div>

        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <FormField
            label="Host port"
            type="number"
            required
            min={1024}
            max={65535}
            className="font-mono-tabular"
            value={port}
            onChange={(e) => setPort(Number.parseInt(e.target.value || '25565', 10))}
          />

          <div className="space-y-1.5">
            <label htmlFor="jvm-preset-select" className="block text-[13px] font-[550] text-[var(--text-primary)]">
              JVM optimization flags
            </label>
            <select
              id="jvm-preset-select"
              value={jvmPreset}
              onChange={(e) => setJvmPreset(e.target.value as JvmPreset)}
              className="w-full min-h-[44px] sm:min-h-[38px] rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[14px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
            >
              <option value="aikar">Aikar's G1GC (Recommended)</option>
              <option value="zgc">Generational ZGC (Java 21+)</option>
              <option value="minimal">Minimal (-Xms / -Xmx only)</option>
            </select>
          </div>
        </div>

        {/* Dynamic public address preview + optional per-server override */}
        <div className="rounded-[10px] bg-[var(--bg-elevated)] p-3.5 shadow-[inset_0_0_0_1px_var(--ring-subtle)] space-y-2.5">
          <FormField
            label="Custom public address (optional — leave blank to inherit global domain)"
            placeholder={resolveJavaAddress({ port, public_address: null }, networkEndpoints)}
            className="font-mono-tabular"
            value={customPublicAddress}
            onChange={(e) => setCustomPublicAddress(e.target.value)}
          />
          <div className="flex flex-wrap items-center justify-between gap-2 text-[12px]">
            <span className="text-[var(--text-muted)]">
              Resolved player address:{' '}
              <strong className="font-mono-tabular text-[var(--text-primary)]">
                {previewPlayerAddress}
              </strong>
            </span>
            <span
              className={`rounded-[6px] px-2 py-0.5 text-[11px] font-medium ${
                customPublicAddress.trim()
                  ? 'bg-[var(--warn-tint)] text-[var(--warn-text)]'
                  : 'bg-[var(--accent-tint)] text-[var(--accent-text)]'
              }`}
            >
              {customPublicAddress.trim() ? 'Custom' : 'Dynamic'}
            </span>
          </div>
        </div>

        {/* Memory + automatic Docker OOM headroom bar */}
        <div className="rounded-[10px] bg-[var(--bg-elevated)] p-3.5 shadow-[inset_0_0_0_1px_var(--ring-subtle)]">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <label htmlFor="ram-slider" className="text-[13px] font-[550] text-[var(--text-primary)]">
              JVM Heap (-Xmx)
            </label>
            <span className="font-mono-tabular text-[12px] text-[var(--text-primary)]">
              {memoryMb} MB heap + {headroomMb} MB headroom ={' '}
              <strong className="text-[var(--accent-text)]">{containerLimitMb} MB container cap</strong>
            </span>
          </div>
          <input
            id="ram-slider"
            type="range"
            min={512}
            max={12288}
            step={512}
            value={memoryMb}
            onChange={(e) => setMemoryMb(Number.parseInt(e.target.value, 10))}
            className="mt-2.5 w-full accent-[var(--accent)]"
          />
          <p className="mt-1 text-[11.5px] text-[var(--text-muted)]">
            Automatic 20% headroom (min 512 MB) prevents silent Linux kernel OOM kills on Metaspace and Netty buffers.
          </p>
        </div>

        <div className="space-y-2 text-[13px]">
          <label className="flex items-center gap-2.5">
            <input
              type="checkbox"
              checked={eulaAccepted}
              onChange={(e) => setEulaAccepted(e.target.checked)}
              className="h-4 w-4 accent-[var(--accent)]"
            />
            <span className="text-[var(--text-primary)]">
              I agree to the{' '}
              <a
                href="https://www.minecraft.net/en-us/eula"
                target="_blank"
                rel="noreferrer"
                className="underline decoration-[var(--ring-hover)] underline-offset-2 hover:text-[var(--accent-text)]"
              >
                Minecraft EULA
              </a>
            </span>
          </label>

          <label className="flex items-center gap-2.5">
            <input
              type="checkbox"
              checked={startAfterCreate}
              onChange={(e) => setStartAfterCreate(e.target.checked)}
              className="h-4 w-4 accent-[var(--accent)]"
            />
            <span className="text-[var(--text-muted)]">
              Start server immediately after provisioning
            </span>
          </label>
        </div>

        {error && (
          <div role="alert" className="rounded-[8px] bg-[var(--danger-tint)] px-3 py-2 text-[13px] text-[var(--danger-text)]">
            {error}
          </div>
        )}

        <div className="flex justify-end gap-2 pt-2">
          <Button variant="secondary" onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="primary"
            loading={submitting}
            disabled={!mcVersion || catalogLoading || (selectedSoftwareMeta ? !selectedSoftwareMeta.readyNow : false)}
          >
            Create server
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

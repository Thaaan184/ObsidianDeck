import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import {
  Download,
  ExternalLink,
  FolderArchive,
  Package,
  Power,
  Search,
  Sparkles,
  Trash2,
  Upload,
} from 'lucide-react';
import { Button } from './ui/Button';
import { CopyButton } from './ui/CopyButton';
import { SegmentedTabs } from './ui/SegmentedTabs';
import { EmptyState, ErrorState, LoadingSkeleton } from './ui/StateViews';
import { StatusBadge } from './ui/StatusBadge';
import {
  api,
  ApiError,
  formatBytes,
  resolveBedrockAddress,
  type ContentSearchResult,
  type ContentSource,
  type InstalledContentItem,
  type PublicNetworkEndpoints,
  type ServerSummary,
} from '../lib/api';

interface ServerContentHubProps {
  server: ServerSummary;
  networkEndpoints: PublicNetworkEndpoints | null;
  canManage: boolean;
  onServerUpdated: () => Promise<void>;
}

const SOURCE_OPTIONS: { id: ContentSource; label: string }[] = [
  { id: 'modrinth', label: 'Modrinth' },
  { id: 'hangar', label: 'Hangar' },
  { id: 'spiget', label: 'Spiget' },
  { id: 'curseforge', label: 'CurseForge' },
  { id: 'modpacks', label: 'Modpacks' },
];

export function ServerContentHub({
  server,
  networkEndpoints,
  canManage,
  onServerUpdated,
}: ServerContentHubProps) {
  const [subTab, setSubTab] = useState<'installed' | 'browse'>('installed');
  const [directory, setDirectory] = useState<'plugins' | 'mods'>('plugins');
  const [items, setItems] = useState<InstalledContentItem[]>([]);
  const [loadingInstalled, setLoadingInstalled] = useState(true);
  const [installedError, setInstalledError] = useState<string | null>(null);

  const [source, setSource] = useState<ContentSource>(() =>
    ['fabric', 'quilt', 'neoforge', 'forge'].includes(server.software) ? 'modrinth' : 'modrinth',
  );
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<ContentSearchResult[]>([]);
  const [cfConfigured, setCfConfigured] = useState(true);
  const [searchMessage, setSearchMessage] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);

  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);

  const jarInputRef = useRef<HTMLInputElement>(null);
  const mrpackInputRef = useRef<HTMLInputElement>(null);
  const serverPackInputRef = useRef<HTMLInputElement>(null);
  const [packUrl, setPackUrl] = useState('');

  const isVanilla = server.software === 'vanilla';

  const loadInstalled = useCallback(async () => {
    if (isVanilla) {
      setLoadingInstalled(false);
      return;
    }
    setLoadingInstalled(true);
    setInstalledError(null);
    try {
      const res = await api.listContent(server.id);
      setDirectory(res.directory as 'plugins' | 'mods');
      setItems(res.items);
    } catch (err) {
      setInstalledError(err instanceof ApiError ? err.message : 'Unable to inspect server content.');
    } finally {
      setLoadingInstalled(false);
    }
  }, [isVanilla, server.id]);

  const runSearch = useCallback(
    async (targetSource: ContentSource, searchQuery: string) => {
      if (isVanilla) return;
      setSearching(true);
      setSearchMessage(null);
      try {
        const res = await api.searchContent(server.id, targetSource, searchQuery, 0);
        setCfConfigured(res.configured);
        setResults(res.results);
        setSearchMessage(res.message);
      } catch (err) {
        setResults([]);
        setSearchMessage(err instanceof ApiError ? err.message : 'Registry search failed.');
      } finally {
        setSearching(false);
      }
    },
    [isVanilla, server.id],
  );

  useEffect(() => {
    void loadInstalled();
  }, [loadInstalled]);

  useEffect(() => {
    if (subTab === 'browse' && !isVanilla) {
      void runSearch(source, query);
    }
    // Intentionally triggers when switching to Browse or changing source tab
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [subTab, source]);

  if (isVanilla) {
    return (
      <EmptyState
        title="Vanilla servers do not support mods or plugins"
        description="Provision a Paper or Purpur server for plugins, or Fabric for mods, to use the Content Hub and GeyserMC crossplay installer."
      />
    );
  }

  const handleInstallResult = async (entry: ContentSearchResult) => {
    setBusyKey(`install-${entry.project_id}`);
    setNotice(null);
    try {
      const report = await api.installContent(server.id, {
        source: entry.source as ContentSource,
        project_id: entry.project_id,
        name: entry.name,
      });
      const mainCount = report.installed.length;
      const depCount = report.dependencies_installed.length;
      const msg =
        report.note ??
        (depCount > 0
          ? `Installed ${entry.name} (${mainCount} file) plus ${depCount} required dependency(s).`
          : `Installed ${entry.name} cleanly into ${directory}/.`);
      setNotice({ tone: 'ok', text: msg });
      await loadInstalled();
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : `Failed to install ${entry.name}.`,
      });
    } finally {
      setBusyKey(null);
    }
  };

  const handleToggle = async (fileName: string) => {
    setBusyKey(`toggle-${fileName}`);
    setNotice(null);
    try {
      const res = await api.toggleContent(server.id, fileName);
      setNotice({
        tone: 'ok',
        text: `${res.file_name} is now ${res.enabled ? 'enabled' : 'disabled'}. Restart the server to apply.`,
      });
      await loadInstalled();
    } catch (err) {
      setNotice({ tone: 'err', text: err instanceof ApiError ? err.message : 'Toggle failed.' });
    } finally {
      setBusyKey(null);
    }
  };

  const handleDelete = async (fileName: string) => {
    setBusyKey(`del-${fileName}`);
    setNotice(null);
    try {
      await api.deleteContent(server.id, fileName);
      setNotice({ tone: 'ok', text: `Removed ${fileName}.` });
      await loadInstalled();
    } catch (err) {
      setNotice({ tone: 'err', text: err instanceof ApiError ? err.message : 'Delete failed.' });
    } finally {
      setBusyKey(null);
    }
  };

  const handleInstallGeyser = async () => {
    setBusyKey('geyser');
    setNotice(null);
    try {
      const res = await api.installGeyser(server.id);
      const names = res.report.installed.map((i) => i.name).join(' + ');
      setNotice({
        tone: 'ok',
        text: res.report.note ?? `Installed ${names} and enabled Bedrock UDP port ${res.bedrock_port}. Restart server to start crossplay.`,
      });
      await Promise.all([loadInstalled(), onServerUpdated()]);
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Unable to install GeyserMC.',
      });
    } finally {
      setBusyKey(null);
    }
  };

  const handleUploadJar = async (file: File) => {
    setBusyKey('upload-jar');
    setNotice(null);
    try {
      const res = await api.uploadContentJar(server.id, file);
      setNotice({ tone: 'ok', text: `Uploaded ${res.item.file_name} into ${directory}/.` });
      await loadInstalled();
    } catch (err) {
      setNotice({ tone: 'err', text: err instanceof ApiError ? err.message : 'JAR upload failed.' });
    } finally {
      setBusyKey(null);
      if (jarInputRef.current) jarInputRef.current.value = '';
    }
  };

  const handleUploadMrpack = async (file: File) => {
    setBusyKey('upload-mrpack');
    setNotice(null);
    try {
      const report = await api.uploadMrpack(server.id, file);
      setNotice({
        tone: 'ok',
        text: report.note ?? `Imported .mrpack (${report.installed.length} JARs installed).`,
      });
      await loadInstalled();
    } catch (err) {
      setNotice({ tone: 'err', text: err instanceof ApiError ? err.message : 'Modpack import failed.' });
    } finally {
      setBusyKey(null);
      if (mrpackInputRef.current) mrpackInputRef.current.value = '';
    }
  };

  const handleUploadServerPack = async (file: File) => {
    setBusyKey('upload-serverpack');
    setNotice(null);
    try {
      const res = await api.uploadServerPackZip(server.id, file);
      setNotice({
        tone: 'ok',
        text: `Extracted ${res.report.files_extracted} file(s) and registered ${res.report.mods_registered} ${directory} JAR(s) from Server Pack.`,
      });
      await loadInstalled();
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Server pack extraction failed.',
      });
    } finally {
      setBusyKey(null);
      if (serverPackInputRef.current) serverPackInputRef.current.value = '';
    }
  };

  const handleInstallPackUrl = async (e: FormEvent) => {
    e.preventDefault();
    if (!packUrl.trim()) return;
    setBusyKey('pack-url');
    setNotice(null);
    try {
      const res = await api.installServerPackUrl(server.id, packUrl.trim());
      setPackUrl('');
      setNotice({
        tone: 'ok',
        text: `Imported Server Pack: ${res.report.files_extracted} files extracted, ${res.report.mods_registered} ${directory} registered.`,
      });
      await loadInstalled();
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Server pack URL import failed.',
      });
    } finally {
      setBusyKey(null);
    }
  };

  const handleSearchSubmit = (e: FormEvent) => {
    e.preventDefault();
    void runSearch(source, query);
  };

  const bedrockAddress = resolveBedrockAddress(server, networkEndpoints);
  const geyserInstalled = items.some((i) => i.file_name.toLowerCase().includes('geyser'));

  return (
    <div className="space-y-5">
      {/* 1-Click GeyserMC + Floodgate Crossplay Banner */}
      <section className="surface-card flex flex-col gap-4 p-5 sm:flex-row sm:items-center sm:justify-between">
        <div className="space-y-1">
          <div className="flex flex-wrap items-center gap-2.5">
            <Sparkles size={16} className="text-[var(--accent-text)]" aria-hidden="true" />
            <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
              Bedrock Crossplay (GeyserMC + Floodgate)
            </h2>
            <StatusBadge
              tone={geyserInstalled && server.bedrock_enabled ? 'ok' : 'neutral'}
              label={geyserInstalled ? 'Installed' : 'Not installed'}
            />
          </div>
          <p className="text-[13px] text-[var(--text-muted)]">
            Allow Minecraft Bedrock Edition players (mobile, console, Windows) to join your Java server over UDP port {server.bedrock_port}.
          </p>
          {server.bedrock_enabled && (
            <div className="flex flex-wrap items-center gap-2 pt-1 text-[12px]">
              <span className="text-[var(--text-muted)]">Bedrock Join:</span>
              <code className="font-mono-tabular text-[var(--accent-text)]">{bedrockAddress}</code>
              <CopyButton value={bedrockAddress} label="Copy Bedrock address" compact />
            </div>
          )}
        </div>

        {canManage && (
          <Button
            variant={geyserInstalled ? 'secondary' : 'primary'}
            size="sm"
            loading={busyKey === 'geyser'}
            disabled={busyKey !== null}
            onClick={() => void handleInstallGeyser()}
          >
            <Download size={14} aria-hidden="true" />
            <span>{geyserInstalled ? 'Update GeyserMC' : 'Install GeyserMC + Floodgate'}</span>
          </Button>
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

      {/* Sub-navigation + Uploads */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <SegmentedTabs
          ariaLabel="Content Hub sections"
          value={subTab}
          onChange={setSubTab}
          items={[
            { id: 'installed', label: `Installed (${directory}/)`, count: items.length },
            { id: 'browse', label: 'Browse Hub' },
          ]}
        />

        {canManage && (
          <div className="flex flex-wrap items-center gap-2">
            <input
              ref={jarInputRef}
              type="file"
              accept=".jar"
              className="hidden"
              onChange={(e) => {
                const file = e.target.files?.[0];
                if (file) void handleUploadJar(file);
              }}
            />
            <input
              ref={mrpackInputRef}
              type="file"
              accept=".mrpack"
              className="hidden"
              onChange={(e) => {
                const file = e.target.files?.[0];
                if (file) void handleUploadMrpack(file);
              }}
            />
            <input
              ref={serverPackInputRef}
              type="file"
              accept=".zip"
              className="hidden"
              onChange={(e) => {
                const file = e.target.files?.[0];
                if (file) void handleUploadServerPack(file);
              }}
            />
            <Button
              variant="secondary"
              size="sm"
              loading={busyKey === 'upload-jar'}
              disabled={busyKey !== null}
              onClick={() => jarInputRef.current?.click()}
            >
              <Upload size={14} aria-hidden="true" />
              <span>Upload .jar</span>
            </Button>
            <Button
              variant="secondary"
              size="sm"
              loading={busyKey === 'upload-mrpack'}
              disabled={busyKey !== null}
              onClick={() => mrpackInputRef.current?.click()}
            >
              <FolderArchive size={14} aria-hidden="true" />
              <span>Import .mrpack</span>
            </Button>
            <Button
              variant="secondary"
              size="sm"
              loading={busyKey === 'upload-serverpack'}
              disabled={busyKey !== null}
              onClick={() => serverPackInputRef.current?.click()}
            >
              <FolderArchive size={14} aria-hidden="true" />
              <span>Server Pack .zip</span>
            </Button>
          </div>
        )}
      </div>

      {canManage && subTab === 'installed' && (
        <form onSubmit={handleInstallPackUrl} className="flex flex-col gap-2 sm:flex-row">
          <label htmlFor="serverpack-url-input" className="sr-only">
            Import Server Pack from HTTPS ZIP URL
          </label>
          <input
            id="serverpack-url-input"
            type="url"
            placeholder="Paste official CurseForge/CDN Server Pack .zip URL (https://...)"
            value={packUrl}
            onChange={(e) => setPackUrl(e.target.value)}
            className="font-mono-tabular min-h-[44px] sm:min-h-[36px] flex-1 rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
          />
          <Button
            type="submit"
            variant="secondary"
            size="sm"
            loading={busyKey === 'pack-url'}
            disabled={!packUrl.trim() || busyKey !== null}
          >
            <Download size={14} aria-hidden="true" />
            <span>Import URL</span>
          </Button>
        </form>
      )}

      {subTab === 'installed' ? (
        loadingInstalled ? (
          <LoadingSkeleton label={`Scanning ${directory}/ directory...`} rows={3} />
        ) : installedError ? (
          <ErrorState
            title="Could not list installed files"
            message={installedError}
            onRetry={() => void loadInstalled()}
          />
        ) : items.length === 0 ? (
          <EmptyState
            title={`No ${directory} installed yet`}
            description={`Switch to Browse Hub to install verified releases from Modrinth, Hangar, Spiget, or CurseForge, or upload a .jar / .mrpack file directly.`}
            action={
              <Button variant="primary" size="sm" onClick={() => setSubTab('browse')}>
                <Search size={14} aria-hidden="true" />
                <span>Browse Hub</span>
              </Button>
            }
          />
        ) : (
          <div className="surface-card divide-y divide-[var(--ring-subtle)]">
            {items.map((item) => (
              <div
                key={item.file_name}
                className="flex flex-col gap-3 px-4 py-3.5 sm:flex-row sm:items-center sm:justify-between"
              >
                <div className="min-w-0 flex-1 space-y-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="truncate text-[14px] font-semibold text-[var(--text-primary)]">
                      {item.name}
                    </span>
                    <StatusBadge
                      tone={item.enabled ? 'ok' : 'neutral'}
                      label={item.enabled ? 'Enabled' : 'Disabled'}
                    />
                    <span className="font-mono-tabular rounded bg-[var(--bg-elevated)] px-1.5 py-0.5 text-[11px] uppercase text-[var(--text-muted)]">
                      {item.source}
                    </span>
                  </div>
                  <p className="font-mono-tabular truncate text-[12px] text-[var(--text-muted)]">
                    {directory}/{item.file_name} · {formatBytes(item.size_bytes)}
                  </p>
                </div>

                {canManage && (
                  <div className="flex shrink-0 items-center gap-2">
                    <Button
                      variant="secondary"
                      size="sm"
                      loading={busyKey === `toggle-${item.file_name}`}
                      disabled={busyKey !== null}
                      onClick={() => void handleToggle(item.file_name)}
                    >
                      <Power size={13} aria-hidden="true" />
                      <span>{item.enabled ? 'Disable' : 'Enable'}</span>
                    </Button>
                    <Button
                      variant="ghost"
                      size="sm"
                      loading={busyKey === `del-${item.file_name}`}
                      disabled={busyKey !== null}
                      onClick={() => void handleDelete(item.file_name)}
                      className="hover:text-[var(--danger-text)]"
                      aria-label={`Delete ${item.file_name}`}
                    >
                      <Trash2 size={14} aria-hidden="true" />
                    </Button>
                  </div>
                )}
              </div>
            ))}
          </div>
        )
      ) : (
        <div className="space-y-4">
          <div className="flex flex-col gap-3 lg:flex-row lg:items-center lg:justify-between">
            <div className="flex flex-wrap gap-1.5">
              {SOURCE_OPTIONS.map((opt) => {
                const active = source === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => setSource(opt.id)}
                    className={`min-h-[38px] rounded-[8px] px-3 text-[13px] font-[550] transition-[background-color,box-shadow,color] duration-150 ${
                      active
                        ? 'bg-[var(--accent-tint)] text-[var(--accent-text)] shadow-[inset_0_0_0_1px_var(--accent)]'
                        : 'bg-[var(--bg-elevated)] text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:text-[var(--text-primary)]'
                    }`}
                  >
                    {opt.label}
                  </button>
                );
              })}
            </div>

            <form onSubmit={handleSearchSubmit} className="flex w-full gap-2 lg:w-auto lg:min-w-[320px]">
              <label htmlFor="hub-search-input" className="sr-only">
                Search mods or plugins
              </label>
              <input
                id="hub-search-input"
                type="search"
                placeholder={`Search ${source} for ${server.software} ${server.mc_version}...`}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                className="min-h-[44px] sm:min-h-[38px] flex-1 rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
              />
              <Button type="submit" variant="primary" size="sm" loading={searching}>
                <Search size={14} aria-hidden="true" />
                <span>Search</span>
              </Button>
            </form>
          </div>

          {searching ? (
            <LoadingSkeleton label={`Querying ${source}...`} rows={4} />
          ) : !cfConfigured && searchMessage ? (
            <EmptyState title="CurseForge API key needed" description={searchMessage} />
          ) : searchMessage && results.length === 0 ? (
            <ErrorState
              title="Registry lookup failed"
              message={searchMessage}
              onRetry={() => void runSearch(source, query)}
            />
          ) : results.length === 0 ? (
            <EmptyState
              title="No matching results"
              description={`Try another search term or switch registry tabs above.`}
            />
          ) : (
            <div className="grid grid-cols-1 gap-3.5 md:grid-cols-2">
              {results.map((hit) => (
                <article
                  key={`${hit.source}-${hit.project_id}`}
                  className="surface-card flex flex-col justify-between gap-4 p-4"
                >
                  <div className="flex items-start gap-3">
                    {hit.icon_url ? (
                      <img
                        src={hit.icon_url}
                        alt=""
                        width={42}
                        height={42}
                        loading="lazy"
                        className="h-[42px] w-[42px] shrink-0 rounded-[9px] bg-[var(--bg-elevated)] object-cover"
                      />
                    ) : (
                      <span
                        aria-hidden="true"
                        className="inline-flex h-[42px] w-[42px] shrink-0 items-center justify-center rounded-[9px] bg-[var(--bg-elevated)] text-[var(--text-muted)]"
                      >
                        <Package size={18} />
                      </span>
                    )}
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-2">
                        <h3 className="truncate text-[14.5px] font-semibold text-[var(--text-primary)]">
                          {hit.name}
                        </h3>
                        {hit.external_url && (
                          <a
                            href={hit.external_url}
                            target="_blank"
                            rel="noreferrer"
                            aria-label={`View ${hit.name} page`}
                            className="shrink-0 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                          >
                            <ExternalLink size={14} aria-hidden="true" />
                          </a>
                        )}
                      </div>
                      <p className="mt-1 line-clamp-2 text-[12.5px] text-[var(--text-muted)]">
                        {hit.description || 'No description provided.'}
                      </p>
                    </div>
                  </div>

                  <div className="flex items-center justify-between gap-2 border-t border-[var(--ring-subtle)] pt-3">
                    <span className="font-mono-tabular truncate text-[11.5px] text-[var(--text-muted)]">
                      {hit.author} · {hit.downloads.toLocaleString()} dl
                    </span>
                    {canManage && (
                      <Button
                        variant="secondary"
                        size="sm"
                        loading={busyKey === `install-${hit.project_id}`}
                        disabled={busyKey !== null}
                        onClick={() => void handleInstallResult(hit)}
                      >
                        <Download size={13} aria-hidden="true" />
                        <span>{hit.source === 'modpacks' ? 'Import pack' : 'Install'}</span>
                      </Button>
                    )}
                  </div>
                </article>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

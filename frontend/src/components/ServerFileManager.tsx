import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import {
  ArrowLeft,
  ChevronRight,
  Download,
  FileCode2,
  FilePlus2,
  FileText,
  Folder,
  FolderArchive,
  FolderPlus,
  Pencil,
  RefreshCw,
  Save,
  Trash2,
  Upload,
} from 'lucide-react';
import { CodeConfigEditor } from './CodeConfigEditor';
import { Button } from './ui/Button';
import { Dialog } from './ui/Dialog';
import { FormField } from './ui/FormField';
import { EmptyState, ErrorState, LoadingSkeleton } from './ui/StateViews';
import { api, ApiError, formatBytes, type FileEntryItem } from '../lib/api';

interface ServerFileManagerProps {
  serverId: string;
  canWrite: boolean;
}

const TEXT_EXTENSIONS = [
  '.properties',
  '.toml',
  '.yml',
  '.yaml',
  '.json',
  '.mcmeta',
  '.txt',
  '.cfg',
  '.conf',
  '.ini',
  '.sh',
  '.bat',
  '.log',
  '.md',
];

function isTextEditable(name: string): boolean {
  const lower = name.toLowerCase();
  return TEXT_EXTENSIONS.some((ext) => lower.endsWith(ext));
}

export function ServerFileManager({ serverId, canWrite }: ServerFileManagerProps) {
  const [cwd, setCwd] = useState('');
  const [entries, setEntries] = useState<FileEntryItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);

  const [openFilePath, setOpenFilePath] = useState<string | null>(null);
  const [editorValue, setEditorValue] = useState('');
  const [savedValue, setSavedValue] = useState('');
  const [loadingFile, setLoadingFile] = useState(false);
  const [savingFile, setSavingFile] = useState(false);

  const [mkdirOpen, setMkdirOpen] = useState(false);
  const [newFolderName, setNewFolderName] = useState('');
  const [newFileOpen, setNewFileOpen] = useState(false);
  const [newFileName, setNewFileName] = useState('');
  const [renameTarget, setRenameTarget] = useState<FileEntryItem | null>(null);
  const [renameNext, setRenameNext] = useState('');
  const [deleteTarget, setDeleteTarget] = useState<FileEntryItem | null>(null);
  const [modalBusy, setModalBusy] = useState(false);

  const uploadInputRef = useRef<HTMLInputElement>(null);

  const loadDir = useCallback(
    async (targetPath = cwd) => {
      setLoading(true);
      setError(null);
      try {
        const res = await api.listFiles(serverId, targetPath);
        setCwd(res.path);
        setEntries(res.entries);
      } catch (err) {
        setError(err instanceof ApiError ? err.message : 'Unable to browse files.');
      } finally {
        setLoading(false);
      }
    },
    [cwd, serverId],
  );

  useEffect(() => {
    void loadDir('');
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [serverId]);

  const openEditor = async (filePath: string) => {
    setLoadingFile(true);
    setNotice(null);
    try {
      const res = await api.readFile(serverId, filePath);
      setOpenFilePath(res.path);
      setEditorValue(res.content);
      setSavedValue(res.content);
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Unable to open file.',
      });
    } finally {
      setLoadingFile(false);
    }
  };

  const handleSaveEditor = async () => {
    if (!openFilePath || !canWrite) return;
    setSavingFile(true);
    setNotice(null);
    try {
      await api.writeFile(serverId, openFilePath, editorValue);
      setSavedValue(editorValue);
      setNotice({ tone: 'ok', text: `Saved ${openFilePath}.` });
      await loadDir(cwd);
    } catch (err) {
      setNotice({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Unable to save file.',
      });
    } finally {
      setSavingFile(false);
    }
  };

  const handleCreateFolder = async (e: FormEvent) => {
    e.preventDefault();
    const clean = newFolderName.trim().replace(/^\/+|\/+$/g, '');
    if (!clean) return;
    setModalBusy(true);
    try {
      const target = cwd ? `${cwd}/${clean}` : clean;
      await api.mkdir(serverId, target);
      setMkdirOpen(false);
      setNewFolderName('');
      await loadDir(cwd);
    } catch (err) {
      setNotice({ tone: 'err', text: err instanceof ApiError ? err.message : 'Failed creating folder.' });
    } finally {
      setModalBusy(false);
    }
  };

  const handleCreateFile = async (e: FormEvent) => {
    e.preventDefault();
    const clean = newFileName.trim().replace(/^\/+|\/+$/g, '');
    if (!clean) return;
    setModalBusy(true);
    try {
      const target = cwd ? `${cwd}/${clean}` : clean;
      await api.writeFile(serverId, target, '');
      setNewFileOpen(false);
      setNewFileName('');
      await loadDir(cwd);
      await openEditor(target);
    } catch (err) {
      setNotice({ tone: 'err', text: err instanceof ApiError ? err.message : 'Failed creating file.' });
    } finally {
      setModalBusy(false);
    }
  };

  const handleRename = async (e: FormEvent) => {
    e.preventDefault();
    if (!renameTarget) return;
    const clean = renameNext.trim();
    if (!clean) return;
    setModalBusy(true);
    try {
      const toPath = cwd ? `${cwd}/${clean}` : clean;
      await api.renameFile(serverId, renameTarget.path, toPath);
      setRenameTarget(null);
      await loadDir(cwd);
    } catch (err) {
      setNotice({ tone: 'err', text: err instanceof ApiError ? err.message : 'Rename failed.' });
    } finally {
      setModalBusy(false);
    }
  };

  const handleDelete = async () => {
    if (!deleteTarget) return;
    setModalBusy(true);
    try {
      await api.deleteFile(serverId, deleteTarget.path);
      setDeleteTarget(null);
      setNotice({ tone: 'ok', text: `Deleted ${deleteTarget.name}.` });
      await loadDir(cwd);
    } catch (err) {
      setNotice({ tone: 'err', text: err instanceof ApiError ? err.message : 'Delete failed.' });
    } finally {
      setModalBusy(false);
    }
  };

  const handleUpload = async (file: File) => {
    setModalBusy(true);
    setNotice(null);
    try {
      const res = await api.uploadFile(serverId, cwd, file);
      setNotice({ tone: 'ok', text: `Uploaded ${res.path} (${formatBytes(res.size_bytes)}).` });
      await loadDir(cwd);
    } catch (err) {
      setNotice({ tone: 'err', text: err instanceof ApiError ? err.message : 'Upload failed.' });
    } finally {
      setModalBusy(false);
      if (uploadInputRef.current) uploadInputRef.current.value = '';
    }
  };

  const handleExtract = async (entry: FileEntryItem) => {
    setModalBusy(true);
    setNotice(null);
    try {
      const res = await api.extractZip(serverId, entry.path, cwd);
      setNotice({
        tone: 'ok',
        text: `Extracted ${res.extracted_files} file(s) from ${entry.name}.`,
      });
      await loadDir(cwd);
    } catch (err) {
      setNotice({ tone: 'err', text: err instanceof ApiError ? err.message : 'Archive extraction failed.' });
    } finally {
      setModalBusy(false);
    }
  };

  if (openFilePath !== null) {
    const dirty = editorValue !== savedValue;
    return (
      <div className="space-y-4">
        <div className="surface-card flex flex-wrap items-center justify-between gap-3 p-4">
          <div className="flex min-w-0 items-center gap-3">
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                setOpenFilePath(null);
                setNotice(null);
              }}
            >
              <ArrowLeft size={14} aria-hidden="true" />
              <span>Back to files</span>
            </Button>
            <span className="font-mono-tabular truncate text-[13px] font-semibold text-[var(--text-primary)]">
              /{openFilePath}
            </span>
            {dirty && (
              <span className="rounded bg-[var(--warn-tint)] px-2 py-0.5 text-[11px] font-medium text-[var(--warn-text)]">
                Unsaved
              </span>
            )}
          </div>

          {canWrite && (
            <Button
              variant="primary"
              size="sm"
              loading={savingFile}
              disabled={!dirty}
              onClick={() => void handleSaveEditor()}
            >
              <Save size={14} aria-hidden="true" />
              <span>Save (Ctrl+S)</span>
            </Button>
          )}
        </div>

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

        {loadingFile ? (
          <LoadingSkeleton label="Loading file..." rows={6} />
        ) : (
          <CodeConfigEditor
            filePath={openFilePath}
            value={editorValue}
            readOnly={!canWrite}
            onChange={setEditorValue}
            onSave={() => void handleSaveEditor()}
          />
        )}
      </div>
    );
  }

  const segments = cwd ? cwd.split('/').filter(Boolean) : [];

  return (
    <div className="space-y-4">
      <div className="surface-card flex flex-col gap-3 p-4 sm:flex-row sm:items-center sm:justify-between">
        <nav aria-label="Directory breadcrumbs" className="flex flex-wrap items-center gap-1 text-[13px]">
          <button
            type="button"
            onClick={() => void loadDir('')}
            className="rounded px-2 py-1 font-mono-tabular font-semibold text-[var(--text-primary)] hover:bg-[var(--tabs-bar-bg)]"
          >
            /root
          </button>
          {segments.map((seg, idx) => {
            const pathUpTo = segments.slice(0, idx + 1).join('/');
            return (
              <span key={pathUpTo} className="inline-flex items-center gap-1">
                <ChevronRight size={14} className="text-[var(--text-muted)]" aria-hidden="true" />
                <button
                  type="button"
                  onClick={() => void loadDir(pathUpTo)}
                  className="font-mono-tabular rounded px-2 py-1 text-[var(--text-muted)] hover:bg-[var(--tabs-bar-bg)] hover:text-[var(--text-primary)]"
                >
                  {seg}
                </button>
              </span>
            );
          })}
        </nav>

        <div className="flex flex-wrap items-center gap-2">
          <Button variant="secondary" size="sm" onClick={() => void loadDir(cwd)} disabled={loading}>
            <RefreshCw size={14} aria-hidden="true" />
            <span>Refresh</span>
          </Button>

          {canWrite && (
            <>
              <input
                ref={uploadInputRef}
                type="file"
                className="hidden"
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  if (f) void handleUpload(f);
                }}
              />
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  setNewFileName('');
                  setNewFileOpen(true);
                }}
              >
                <FilePlus2 size={14} aria-hidden="true" />
                <span>New file</span>
              </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  setNewFolderName('');
                  setMkdirOpen(true);
                }}
              >
                <FolderPlus size={14} aria-hidden="true" />
                <span>New folder</span>
              </Button>
              <Button
                variant="primary"
                size="sm"
                loading={modalBusy}
                onClick={() => uploadInputRef.current?.click()}
              >
                <Upload size={14} aria-hidden="true" />
                <span>Upload</span>
              </Button>
            </>
          )}
        </div>
      </div>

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

      {loading ? (
        <LoadingSkeleton label="Loading files..." rows={5} />
      ) : error ? (
        <ErrorState title="Could not read folder" message={error} onRetry={() => void loadDir(cwd)} />
      ) : entries.length === 0 ? (
        <EmptyState
          title="Empty directory"
          description="Create a new config file, create a subfolder, or upload files into this directory."
        />
      ) : (
        <div className="surface-card divide-y divide-[var(--ring-subtle)]">
          {entries.map((entry) => {
            const editable = !entry.is_dir && isTextEditable(entry.name);
            const isZip = !entry.is_dir && entry.name.toLowerCase().endsWith('.zip');
            return (
              <div
                key={entry.path}
                className="flex flex-col gap-2.5 px-4 py-3 hover:bg-[var(--tabs-bar-bg)] sm:flex-row sm:items-center sm:justify-between"
              >
                <div className="flex min-w-0 flex-1 items-center gap-3">
                  {entry.is_dir ? (
                    <Folder size={17} className="shrink-0 text-[var(--accent-text)]" aria-hidden="true" />
                  ) : editable ? (
                    <FileCode2 size={17} className="shrink-0 text-[var(--text-muted)]" aria-hidden="true" />
                  ) : (
                    <FileText size={17} className="shrink-0 text-[var(--text-muted)]" aria-hidden="true" />
                  )}

                  {entry.is_dir || editable ? (
                    <button
                      type="button"
                      onClick={() =>
                        entry.is_dir ? void loadDir(entry.path) : void openEditor(entry.path)
                      }
                      className="font-mono-tabular truncate text-left text-[13.5px] font-medium text-[var(--text-primary)] hover:text-[var(--accent-text)]"
                    >
                      {entry.name}
                    </button>
                  ) : (
                    <span className="font-mono-tabular truncate text-[13.5px] text-[var(--text-primary)]">
                      {entry.name}
                    </span>
                  )}
                </div>

                <div className="flex flex-wrap items-center justify-between gap-3 sm:justify-end">
                  <span className="font-mono-tabular text-[12px] text-[var(--text-muted)]">
                    {entry.is_dir ? 'Folder' : formatBytes(entry.size_bytes)}
                  </span>

                  <div className="flex items-center gap-1">
                    {editable && (
                      <Button variant="ghost" size="sm" onClick={() => void openEditor(entry.path)}>
                        <span>Edit</span>
                      </Button>
                    )}
                    {isZip && canWrite && (
                      <Button
                        variant="ghost"
                        size="sm"
                        disabled={modalBusy}
                        onClick={() => void handleExtract(entry)}
                      >
                        <FolderArchive size={14} aria-hidden="true" />
                        <span>Extract</span>
                      </Button>
                    )}
                    {!entry.is_dir && (
                      <a
                        href={api.downloadFileUrl(serverId, entry.path)}
                        download={entry.name}
                        aria-label={`Download ${entry.name}`}
                        className="inline-flex min-h-[44px] sm:min-h-[34px] items-center justify-center rounded-[8px] px-2.5 text-[var(--text-muted)] hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)]"
                      >
                        <Download size={14} aria-hidden="true" />
                      </a>
                    )}
                    {canWrite && (
                      <>
                        <Button
                          variant="ghost"
                          size="sm"
                          aria-label={`Rename ${entry.name}`}
                          onClick={() => {
                            setRenameTarget(entry);
                            setRenameNext(entry.name);
                          }}
                        >
                          <Pencil size={14} aria-hidden="true" />
                        </Button>
                        <Button
                          variant="ghost"
                          size="sm"
                          aria-label={`Delete ${entry.name}`}
                          onClick={() => setDeleteTarget(entry)}
                          className="hover:text-[var(--danger-text)]"
                        >
                          <Trash2 size={14} aria-hidden="true" />
                        </Button>
                      </>
                    )}
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* New Folder Dialog */}
      <Dialog open={mkdirOpen} onClose={() => setMkdirOpen(false)} title="Create folder">
        <form onSubmit={handleCreateFolder} className="space-y-4">
          <FormField
            label="Folder name"
            required
            placeholder="config"
            value={newFolderName}
            onChange={(e) => setNewFolderName(e.target.value)}
          />
          <div className="flex justify-end gap-2">
            <Button variant="secondary" onClick={() => setMkdirOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" loading={modalBusy}>
              Create folder
            </Button>
          </div>
        </form>
      </Dialog>

      {/* New File Dialog */}
      <Dialog open={newFileOpen} onClose={() => setNewFileOpen(false)} title="Create text file">
        <form onSubmit={handleCreateFile} className="space-y-4">
          <FormField
            label="File name"
            required
            placeholder="custom.yml"
            value={newFileName}
            onChange={(e) => setNewFileName(e.target.value)}
          />
          <div className="flex justify-end gap-2">
            <Button variant="secondary" onClick={() => setNewFileOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" loading={modalBusy}>
              Create & edit
            </Button>
          </div>
        </form>
      </Dialog>

      {/* Rename Dialog */}
      <Dialog
        open={Boolean(renameTarget)}
        onClose={() => setRenameTarget(null)}
        title={`Rename ${renameTarget?.name ?? 'item'}`}
      >
        <form onSubmit={handleRename} className="space-y-4">
          <FormField
            label="New name"
            required
            value={renameNext}
            onChange={(e) => setRenameNext(e.target.value)}
          />
          <div className="flex justify-end gap-2">
            <Button variant="secondary" onClick={() => setRenameTarget(null)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" loading={modalBusy}>
              Rename
            </Button>
          </div>
        </form>
      </Dialog>

      {/* Delete Confirmation Dialog */}
      <Dialog
        open={Boolean(deleteTarget)}
        onClose={() => setDeleteTarget(null)}
        title={`Delete ${deleteTarget?.name ?? 'item'}?`}
        description={
          deleteTarget?.is_dir
            ? 'This permanently removes the folder and everything inside it.'
            : 'This permanently deletes the file from disk.'
        }
      >
        <div className="flex justify-end gap-2">
          <Button variant="secondary" autoFocus onClick={() => setDeleteTarget(null)}>
            Cancel
          </Button>
          <Button variant="danger" loading={modalBusy} onClick={() => void handleDelete()}>
            Delete
          </Button>
        </div>
      </Dialog>
    </div>
  );
}

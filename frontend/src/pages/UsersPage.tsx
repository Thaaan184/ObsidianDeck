import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { Lock, Pencil, Plus, Trash2 } from 'lucide-react';
import { Button } from '../components/ui/Button';
import { Dialog } from '../components/ui/Dialog';
import { FormField } from '../components/ui/FormField';
import { EmptyState, ErrorState, LoadingSkeleton } from '../components/ui/StateViews';
import { StatusBadge } from '../components/ui/StatusBadge';
import {
  ALL_GLOBAL_PERMISSIONS,
  api,
  ApiError,
  type GlobalPermission,
  type ManagedUser,
  type Role,
  type UserProfile,
} from '../lib/api';

interface UsersPageProps {
  currentUser: UserProfile;
}

export function UsersPage({ currentUser }: UsersPageProps) {
  const [users, setUsers] = useState<ManagedUser[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [createOpen, setCreateOpen] = useState(false);
  const [editingUser, setEditingUser] = useState<ManagedUser | null>(null);
  const [deletingUser, setDeletingUser] = useState<ManagedUser | null>(null);

  const [formUsername, setFormUsername] = useState('');
  const [formEmail, setFormEmail] = useState('');
  const [formPassword, setFormPassword] = useState('');
  const [formRole, setFormRole] = useState<Role>('sub_user');
  const [formPerms, setFormPerms] = useState<GlobalPermission[]>([]);
  const [formActive, setFormActive] = useState(true);
  const [formError, setFormError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const loadUsers = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await api.listUsers();
      setUsers(res.users);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Unable to load users.');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadUsers();
  }, [loadUsers]);

  const openCreateModal = () => {
    setFormUsername('');
    setFormEmail('');
    setFormPassword('');
    setFormRole('sub_user');
    setFormPerms([]);
    setFormActive(true);
    setFormError(null);
    setCreateOpen(true);
  };

  const openEditModal = (u: ManagedUser) => {
    setFormEmail(u.email ?? '');
    setFormPassword('');
    setFormRole(u.role);
    setFormPerms(u.global_permissions);
    setFormActive(u.is_active);
    setFormError(null);
    setEditingUser(u);
  };

  const togglePerm = (perm: GlobalPermission) => {
    setFormPerms((prev) =>
      prev.includes(perm) ? prev.filter((p) => p !== perm) : [...prev, perm],
    );
  };

  const handleCreate = async (e: FormEvent) => {
    e.preventDefault();
    setFormError(null);
    if (formPassword.length < 10) {
      setFormError('Password must be at least 10 characters.');
      return;
    }
    setSaving(true);
    try {
      await api.createUser({
        username: formUsername.trim(),
        email: formEmail.trim() || undefined,
        password: formPassword,
        role: formRole,
        global_permissions: formRole === 'sub_admin' ? formPerms : [],
      });
      setCreateOpen(false);
      await loadUsers();
    } catch (err) {
      setFormError(err instanceof ApiError ? err.message : 'Failed to create user.');
    } finally {
      setSaving(false);
    }
  };

  const handleUpdate = async (e: FormEvent) => {
    e.preventDefault();
    if (!editingUser) return;
    setFormError(null);
    if (formPassword.length > 0 && formPassword.length < 10) {
      setFormError('New password must be at least 10 characters.');
      return;
    }
    setSaving(true);
    try {
      await api.updateUser(editingUser.id, {
        email: formEmail.trim(),
        password: formPassword || undefined,
        role: formRole,
        global_permissions: formRole === 'sub_admin' ? formPerms : [],
        is_active: formActive,
      });
      setEditingUser(null);
      await loadUsers();
    } catch (err) {
      setFormError(err instanceof ApiError ? err.message : 'Failed to update user.');
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async () => {
    if (!deletingUser) return;
    setSaving(true);
    setFormError(null);
    try {
      await api.deleteUser(deletingUser.id);
      setDeletingUser(null);
      await loadUsers();
    } catch (err) {
      setFormError(err instanceof ApiError ? err.message : 'Failed to delete user.');
    } finally {
      setSaving(false);
    }
  };

  const canModifyTarget = (target: ManagedUser) => {
    if (target.role === 'owner') return false;
    if (currentUser.role === 'owner') return true;
    return target.role === 'sub_user';
  };

  const roleBadgeProps = (u: ManagedUser) => ({
    tone: (u.role === 'owner' ? 'ok' : u.is_active ? 'neutral' : 'danger') as 'ok' | 'neutral' | 'danger',
    label: !u.is_active
      ? 'Disabled'
      : u.role === 'owner'
        ? 'Owner'
        : u.role === 'sub_admin'
          ? 'Sub-Admin'
          : 'Sub-User',
  });

  const renderCapabilities = (u: ManagedUser) => {
    if (u.role === 'owner') {
      return <span className="font-medium text-[var(--text-primary)]">All capabilities (Root)</span>;
    }
    if (u.role === 'sub_user') {
      return <span>Per-server only</span>;
    }
    if (u.global_permissions.length === 0) {
      return <span>None assigned</span>;
    }
    return (
      <div className="flex flex-wrap gap-1.5">
        {u.global_permissions.map((perm) => (
          <span
            key={perm}
            className="font-mono-tabular rounded bg-[var(--bg-elevated)] px-2 py-0.5 text-[11px] text-[var(--text-primary)]"
          >
            {perm}
          </span>
        ))}
      </div>
    );
  };

  const renderUserActions = (u: ManagedUser, buttonVariant: 'ghost' | 'secondary') => {
    if (u.role === 'owner') {
      return (
        <span className="inline-flex items-center gap-1 text-[12px] text-[var(--text-muted)]">
          <Lock size={13} aria-hidden="true" />
          <span>Immutable</span>
        </span>
      );
    }
    if (!canModifyTarget(u)) {
      return <span className="text-[12px] text-[var(--text-muted)]">Owner managed</span>;
    }
    return (
      <div className="inline-flex items-center gap-1.5">
        <Button
          variant={buttonVariant}
          size="sm"
          onClick={() => openEditModal(u)}
          aria-label={`Edit ${u.username}`}
        >
          <Pencil size={14} aria-hidden="true" />
          <span>Edit</span>
        </Button>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => {
            setFormError(null);
            setDeletingUser(u);
          }}
          aria-label={`Delete ${u.username}`}
          className="hover:text-[var(--danger-text)]"
        >
          <Trash2 size={14} aria-hidden="true" />
          <span>Delete</span>
        </Button>
      </div>
    );
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-col gap-4 sm:flex-row sm:items-end sm:justify-between">
        <div>
          <h1 className="text-page-title text-[var(--text-primary)]">
            Users & Access
          </h1>
          <p className="mt-1 text-[14px] text-[var(--text-muted)]">
            Delegate Sub-Admin global capabilities or restrict Sub-Users to assigned servers.
          </p>
        </div>
        <Button variant="primary" onClick={openCreateModal}>
          <Plus size={16} aria-hidden="true" />
          <span>Add user</span>
        </Button>
      </div>

      {loading ? (
        <LoadingSkeleton label="Loading user directory..." rows={4} />
      ) : error ? (
        <ErrorState title="Could not load users" message={error} onRetry={() => void loadUsers()} />
      ) : users.length === 0 ? (
        <EmptyState
          title="No accounts found"
          description="Create Sub-Admin or Sub-User accounts to share panel operations safely."
        />
      ) : (
        <>
          <div className="space-y-3 md:hidden">
            {users.map((u) => {
              const roleBadge = roleBadgeProps(u);
              return (
                <article key={u.id} className="surface-card space-y-3 p-4">
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0">
                      <h2 className="truncate text-[14.5px] font-semibold text-[var(--text-primary)]">
                        {u.username}
                      </h2>
                      {u.email && (
                        <p className="truncate text-[12px] text-[var(--text-muted)]">{u.email}</p>
                      )}
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                      <StatusBadge tone={roleBadge.tone} label={roleBadge.label} />
                      <StatusBadge
                        tone={u.totp_enabled ? 'ok' : 'warn'}
                        label={u.totp_enabled ? '2FA On' : '2FA Off'}
                      />
                    </div>
                  </div>

                  <div className="text-[12.5px] text-[var(--text-muted)]">
                    {renderCapabilities(u)}
                  </div>

                  <div className="flex items-center justify-end border-t border-[var(--ring-subtle)] pt-3">
                    {renderUserActions(u, 'secondary')}
                  </div>
                </article>
              );
            })}
          </div>

          <div className="surface-card hidden overflow-hidden md:block">
            <div className="overflow-x-auto overscroll-x-contain">
              <table className="w-full min-w-[680px] border-collapse text-left text-[13px]">
                <thead>
                  <tr className="bg-[var(--bg-elevated)] text-[12px] font-semibold text-[var(--text-muted)] shadow-[inset_0_-1px_0_0_var(--ring-subtle)]">
                    <th className="px-4 py-3">Account</th>
                    <th className="px-4 py-3">Role</th>
                    <th className="px-4 py-3">2FA</th>
                    <th className="px-4 py-3">Global Capabilities</th>
                    <th className="px-4 py-3 text-right">Manage</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-[var(--ring-subtle)]">
                  {users.map((u) => {
                    const roleBadge = roleBadgeProps(u);
                    return (
                      <tr key={u.id} className="hover:bg-[var(--tabs-bar-bg)]">
                        <td className="px-4 py-3.5">
                          <div className="font-semibold text-[var(--text-primary)]">{u.username}</div>
                          {u.email && (
                            <div className="text-[12px] text-[var(--text-muted)]">{u.email}</div>
                          )}
                        </td>
                        <td className="px-4 py-3.5">
                          <StatusBadge tone={roleBadge.tone} label={roleBadge.label} />
                        </td>
                        <td className="px-4 py-3.5">
                          <StatusBadge
                            tone={u.totp_enabled ? 'ok' : 'warn'}
                            label={u.totp_enabled ? 'Enabled' : 'Off'}
                          />
                        </td>
                        <td className="px-4 py-3.5 text-[var(--text-muted)]">
                          {renderCapabilities(u)}
                        </td>
                        <td className="px-4 py-3.5 text-right">{renderUserActions(u, 'ghost')}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </div>
        </>
      )}

      {/* Create User Modal */}
      <Dialog
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title="Create panel account"
        description="Assign either a Sub-Admin with selected global capabilities or a server-scoped Sub-User."
      >
        <form onSubmit={handleCreate} className="space-y-4">
          <FormField
            label="Username"
            required
            minLength={3}
            maxLength={32}
            placeholder="moderator_name"
            value={formUsername}
            onChange={(e) => setFormUsername(e.target.value)}
          />
          <FormField
            label="Email (optional)"
            type="email"
            placeholder="member@domain.local"
            value={formEmail}
            onChange={(e) => setFormEmail(e.target.value)}
          />
          <FormField
            label="Initial password"
            type="password"
            required
            minLength={10}
            placeholder="Minimum 10 characters"
            value={formPassword}
            onChange={(e) => setFormPassword(e.target.value)}
          />

          <div className="space-y-1.5">
            <label htmlFor="create-role" className="block text-[13px] font-medium text-[var(--text-primary)]">
              Role
            </label>
            <select
              id="create-role"
              value={formRole}
              onChange={(e) => {
                const next = e.target.value as Role;
                setFormRole(next);
                if (next === 'sub_user') setFormPerms([]);
              }}
              className="w-full min-h-[44px] sm:min-h-[38px] rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[14px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
            >
              <option value="sub_user">Sub-User (Per-server permissions only)</option>
              {currentUser.role === 'owner' && (
                <option value="sub_admin">Sub-Admin (Configurable global capabilities)</option>
              )}
            </select>
          </div>

          {formRole === 'sub_admin' && (
            <fieldset className="space-y-2 rounded-[10px] bg-[var(--bg-elevated)] p-3.5 shadow-[inset_0_0_0_1px_var(--ring-subtle)]">
              <legend className="px-1 text-[12px] font-semibold text-[var(--text-primary)]">
                Global capabilities
              </legend>
              {ALL_GLOBAL_PERMISSIONS.map((perm) => (
                <label key={perm.id} className="flex items-start gap-2.5 text-[13px]">
                  <input
                    type="checkbox"
                    checked={formPerms.includes(perm.id)}
                    onChange={() => togglePerm(perm.id)}
                    className="mt-0.5 h-4 w-4 accent-[var(--accent)]"
                  />
                  <span>
                    <span className="font-medium text-[var(--text-primary)]">{perm.label}</span>
                    <span className="block text-[12px] text-[var(--text-muted)]">{perm.description}</span>
                  </span>
                </label>
              ))}
            </fieldset>
          )}

          {formError && (
            <div role="alert" className="rounded-[8px] bg-[var(--danger-tint)] px-3 py-2 text-[13px] text-[var(--danger-text)]">
              {formError}
            </div>
          )}

          <div className="flex justify-end gap-2 pt-2">
            <Button variant="secondary" onClick={() => setCreateOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" loading={saving}>
              Create account
            </Button>
          </div>
        </form>
      </Dialog>

      {/* Edit User Modal */}
      <Dialog
        open={Boolean(editingUser)}
        onClose={() => setEditingUser(null)}
        title={`Edit ${editingUser?.username ?? 'account'}`}
      >
        <form onSubmit={handleUpdate} className="space-y-4">
          <FormField
            label="Email"
            type="email"
            placeholder="member@domain.local"
            value={formEmail}
            onChange={(e) => setFormEmail(e.target.value)}
          />
          <FormField
            label="Reset password (leave blank to keep current)"
            type="password"
            placeholder="Minimum 10 characters"
            value={formPassword}
            onChange={(e) => setFormPassword(e.target.value)}
          />

          {currentUser.role === 'owner' && (
            <div className="space-y-1.5">
              <label htmlFor="edit-role" className="block text-[13px] font-medium text-[var(--text-primary)]">
                Role
              </label>
              <select
                id="edit-role"
                value={formRole}
                onChange={(e) => {
                  const next = e.target.value as Role;
                  setFormRole(next);
                  if (next === 'sub_user') setFormPerms([]);
                }}
                className="w-full min-h-[44px] sm:min-h-[38px] rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[14px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
              >
                <option value="sub_user">Sub-User</option>
                <option value="sub_admin">Sub-Admin</option>
              </select>
            </div>
          )}

          {formRole === 'sub_admin' && currentUser.role === 'owner' && (
            <fieldset className="space-y-2 rounded-[10px] bg-[var(--bg-elevated)] p-3.5 shadow-[inset_0_0_0_1px_var(--ring-subtle)]">
              <legend className="px-1 text-[12px] font-semibold text-[var(--text-primary)]">
                Global capabilities
              </legend>
              {ALL_GLOBAL_PERMISSIONS.map((perm) => (
                <label key={perm.id} className="flex items-start gap-2.5 text-[13px]">
                  <input
                    type="checkbox"
                    checked={formPerms.includes(perm.id)}
                    onChange={() => togglePerm(perm.id)}
                    className="mt-0.5 h-4 w-4 accent-[var(--accent)]"
                  />
                  <span className="font-medium text-[var(--text-primary)]">{perm.label}</span>
                </label>
              ))}
            </fieldset>
          )}

          <label className="flex items-center gap-2.5 text-[13px]">
            <input
              type="checkbox"
              checked={formActive}
              onChange={(e) => setFormActive(e.target.checked)}
              className="h-4 w-4 accent-[var(--accent)]"
            />
            <span className="font-medium text-[var(--text-primary)]">Account enabled</span>
          </label>

          {formError && (
            <div role="alert" className="rounded-[8px] bg-[var(--danger-tint)] px-3 py-2 text-[13px] text-[var(--danger-text)]">
              {formError}
            </div>
          )}

          <div className="flex justify-end gap-2 pt-2">
            <Button variant="secondary" onClick={() => setEditingUser(null)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" loading={saving}>
              Save changes
            </Button>
          </div>
        </form>
      </Dialog>

      {/* Delete Confirmation Modal with autofocus on Cancel */}
      <Dialog
        open={Boolean(deletingUser)}
        onClose={() => setDeletingUser(null)}
        title={`Delete ${deletingUser?.username ?? 'user'}?`}
        description="This revokes all active sessions and removes the user permanently."
      >
        {formError && (
          <div role="alert" className="mb-3 rounded-[8px] bg-[var(--danger-tint)] px-3 py-2 text-[13px] text-[var(--danger-text)]">
            {formError}
          </div>
        )}
        <div className="flex justify-end gap-2">
          <Button variant="secondary" autoFocus onClick={() => setDeletingUser(null)}>
            Cancel
          </Button>
          <Button variant="danger" loading={saving} onClick={() => void handleDelete()}>
            Delete account
          </Button>
        </div>
      </Dialog>
    </div>
  );
}

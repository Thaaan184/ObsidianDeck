import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { Copy, ShieldAlert, ShieldCheck, Trash2 } from 'lucide-react';
import { Button } from '../components/ui/Button';
import { FormField } from '../components/ui/FormField';
import { SegmentedTabs } from '../components/ui/SegmentedTabs';
import { StatusBadge } from '../components/ui/StatusBadge';
import { api, ApiError, type SessionEntry, type UserProfile } from '../lib/api';
import {
  applyThemePreference,
  getThemePreference,
  subscribeThemeSync,
  type ThemePreference,
} from '../lib/theme';

interface SettingsPageProps {
  user: UserProfile;
  onUserUpdated: (next: UserProfile) => void;
}

export function SettingsPage({ user, onUserUpdated }: SettingsPageProps) {
  const [themePref, setThemePref] = useState<ThemePreference>(() => getThemePreference());
  const [systemDark, setSystemDark] = useState(
    () => window.matchMedia('(prefers-color-scheme: dark)').matches,
  );

  const [currentPassword, setCurrentPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [pwMessage, setPwMessage] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);
  const [pwSaving, setPwSaving] = useState(false);

  const [enrollData, setEnrollData] = useState<{
    secret: string;
    otpauth_url: string;
    qr_base64: string;
  } | null>(null);
  const [confirmCode, setConfirmCode] = useState('');
  const [recoveryCodes, setRecoveryCodes] = useState<string[] | null>(null);
  const [disablePassword, setDisablePassword] = useState('');
  const [twoFaError, setTwoFaError] = useState<string | null>(null);
  const [twoFaBusy, setTwoFaBusy] = useState(false);

  const [sessions, setSessions] = useState<SessionEntry[]>([]);
  const [currentSessionId, setCurrentSessionId] = useState('');

  useEffect(() => {
    const unsub = subscribeThemeSync(setThemePref);
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    const onMq = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    mq.addEventListener('change', onMq);
    return () => {
      unsub();
      mq.removeEventListener('change', onMq);
    };
  }, []);

  const loadSessions = useCallback(async () => {
    try {
      const res = await api.sessions();
      setSessions(res.sessions);
      setCurrentSessionId(res.current_session_id);
    } catch {
      // Handled gracefully
    }
  }, []);

  useEffect(() => {
    void loadSessions();
  }, [loadSessions]);

  const handleThemeChange = (next: ThemePreference) => {
    setThemePref(next);
    applyThemePreference(next);
  };

  const handlePasswordChange = async (e: FormEvent) => {
    e.preventDefault();
    setPwMessage(null);
    if (newPassword.length < 10) {
      setPwMessage({ tone: 'err', text: 'New password must be at least 10 characters.' });
      return;
    }
    setPwSaving(true);
    try {
      await api.changePassword({ current_password: currentPassword, new_password: newPassword });
      setCurrentPassword('');
      setNewPassword('');
      setPwMessage({ tone: 'ok', text: 'Password updated. All other sessions were signed out.' });
      await loadSessions();
    } catch (err) {
      setPwMessage({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Unable to change password.',
      });
    } finally {
      setPwSaving(false);
    }
  };

  const handleStartEnroll = async () => {
    setTwoFaError(null);
    setTwoFaBusy(true);
    try {
      const data = await api.enrollTwoFa();
      setEnrollData(data);
      setRecoveryCodes(null);
    } catch (err) {
      setTwoFaError(err instanceof ApiError ? err.message : 'Unable to start 2FA enrollment.');
    } finally {
      setTwoFaBusy(false);
    }
  };

  const handleConfirmEnroll = async (e: FormEvent) => {
    e.preventDefault();
    setTwoFaError(null);
    setTwoFaBusy(true);
    try {
      const res = await api.confirmTwoFa(confirmCode.trim());
      setRecoveryCodes(res.recovery_codes);
      setEnrollData(null);
      setConfirmCode('');
      onUserUpdated({ ...user, totp_enabled: true });
    } catch (err) {
      setTwoFaError(err instanceof ApiError ? err.message : 'Invalid verification code.');
    } finally {
      setTwoFaBusy(false);
    }
  };

  const handleDisableTwoFa = async (e: FormEvent) => {
    e.preventDefault();
    setTwoFaError(null);
    setTwoFaBusy(true);
    try {
      await api.disableTwoFa(disablePassword);
      setDisablePassword('');
      setRecoveryCodes(null);
      onUserUpdated({ ...user, totp_enabled: false });
    } catch (err) {
      setTwoFaError(err instanceof ApiError ? err.message : 'Unable to disable 2FA.');
    } finally {
      setTwoFaBusy(false);
    }
  };

  const handleRevokeSession = async (id: string) => {
    try {
      await api.revokeSession(id);
      await loadSessions();
    } catch {
      // Ignore error
    }
  };

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-[24px] font-bold tracking-[-0.025em] text-[var(--text-primary)]">
          Account & Display Settings
        </h1>
        <p className="mt-1 text-[14px] text-[var(--text-muted)]">
          Manage your appearance preference, password, two-factor authentication, and active sessions.
        </p>
      </div>

      {/* Display Theme */}
      <section className="surface-card p-5 sm:p-6">
        <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <div>
            <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">Color scheme</h2>
            <p className="mt-1 text-[13px] text-[var(--text-muted)]">
              Choose Obsidian Dark, Warm Stone Light, or follow your operating system.
            </p>
          </div>
          <SegmentedTabs
            ariaLabel="Select color scheme"
            value={themePref}
            onChange={handleThemeChange}
            items={[
              {
                id: 'system',
                label: `System (${systemDark ? 'Dark' : 'Light'})`,
              },
              { id: 'dark', label: 'Dark' },
              { id: 'light', label: 'Light' },
            ]}
          />
        </div>
      </section>

      <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
        {/* Password Change */}
        <section className="surface-card p-5 sm:p-6">
          <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">Password</h2>
          <p className="mt-1 text-[13px] text-[var(--text-muted)]">
            Updating your password automatically terminates all other active browser sessions.
          </p>
          <form onSubmit={handlePasswordChange} className="mt-4 space-y-3.5">
            <FormField
              label="Current password"
              type="password"
              required
              autoComplete="current-password"
              value={currentPassword}
              onChange={(e) => setCurrentPassword(e.target.value)}
            />
            <FormField
              label="New password"
              type="password"
              required
              minLength={10}
              autoComplete="new-password"
              placeholder="Minimum 10 characters"
              value={newPassword}
              onChange={(e) => setNewPassword(e.target.value)}
            />
            {pwMessage && (
              <p
                role="status"
                className={`rounded-[8px] px-3 py-2 text-[13px] font-medium ${
                  pwMessage.tone === 'ok'
                    ? 'bg-[var(--accent-tint)] text-[var(--accent-text)]'
                    : 'bg-[var(--danger-tint)] text-[var(--danger-text)]'
                }`}
              >
                {pwMessage.text}
              </p>
            )}
            <Button type="submit" variant="primary" loading={pwSaving}>
              Update password
            </Button>
          </form>
        </section>

        {/* TOTP 2FA */}
        <section className="surface-card p-5 sm:p-6">
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
              Two-factor authentication
            </h2>
            <StatusBadge
              tone={user.totp_enabled ? 'ok' : 'warn'}
              label={user.totp_enabled ? 'Protected' : 'Not enabled'}
            />
          </div>

          {!user.totp_enabled && !enrollData && (
            <div className="mt-3 space-y-4">
              <p className="text-[13px] text-[var(--text-muted)]">
                Add an authenticator app (TOTP) and receive 8 single-use recovery codes.
              </p>
              <Button variant="primary" loading={twoFaBusy} onClick={() => void handleStartEnroll()}>
                <ShieldCheck size={16} aria-hidden="true" />
                <span>Enable two-factor auth</span>
              </Button>
            </div>
          )}

          {enrollData && (
            <form onSubmit={handleConfirmEnroll} className="mt-4 space-y-4">
              <div className="flex flex-col items-start gap-4 sm:flex-row sm:items-center">
                <img
                  src={`data:image/png;base64,${enrollData.qr_base64}`}
                  alt="Scan this QR code with your authenticator app"
                  width={136}
                  height={136}
                  className="rounded-[8px] bg-white p-2"
                />
                <div className="min-w-0 flex-1 space-y-2">
                  <p className="text-[13px] text-[var(--text-muted)]">
                    Scan the QR code or enter this manual secret key:
                  </p>
                  <div className="flex items-center gap-2">
                    <code className="font-mono-tabular truncate rounded bg-[var(--bg-elevated)] px-2.5 py-1 text-[12px] text-[var(--text-primary)]">
                      {enrollData.secret}
                    </code>
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => void navigator.clipboard.writeText(enrollData.secret)}
                      aria-label="Copy 2FA secret"
                    >
                      <Copy size={13} aria-hidden="true" />
                    </Button>
                  </div>
                </div>
              </div>

              <FormField
                label="Confirm 6-digit code"
                required
                placeholder="123456"
                className="font-mono-tabular"
                value={confirmCode}
                onChange={(e) => setConfirmCode(e.target.value)}
              />

              <div className="flex gap-2">
                <Button variant="secondary" onClick={() => setEnrollData(null)}>
                  Cancel
                </Button>
                <Button type="submit" variant="primary" loading={twoFaBusy}>
                  Verify & activate
                </Button>
              </div>
            </form>
          )}

          {recoveryCodes && (
            <div className="mt-4 rounded-[10px] bg-[var(--warn-tint)] p-4">
              <div className="flex items-center gap-2 text-[13px] font-semibold text-[var(--warn-text)]">
                <ShieldAlert size={16} aria-hidden="true" />
                <span>Save these single-use recovery codes now</span>
              </div>
              <div className="mt-2 grid grid-cols-2 gap-1.5">
                {recoveryCodes.map((c) => (
                  <code
                    key={c}
                    className="font-mono-tabular rounded bg-[var(--bg-surface)] px-2 py-1 text-center text-[12px] text-[var(--text-primary)]"
                  >
                    {c}
                  </code>
                ))}
              </div>
              <div className="mt-3">
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => void navigator.clipboard.writeText(recoveryCodes.join('\n'))}
                >
                  <Copy size={13} aria-hidden="true" />
                  <span>Copy all codes</span>
                </Button>
              </div>
            </div>
          )}

          {user.totp_enabled && (
            <form onSubmit={handleDisableTwoFa} className="mt-4 space-y-3 border-t border-[var(--ring-subtle)] pt-4">
              <FormField
                label="Disable 2FA (enter current password)"
                type="password"
                required
                value={disablePassword}
                onChange={(e) => setDisablePassword(e.target.value)}
              />
              <Button type="submit" variant="danger" size="sm" loading={twoFaBusy}>
                Disable two-factor auth
              </Button>
            </form>
          )}

          {twoFaError && (
            <p role="alert" className="mt-3 rounded-[8px] bg-[var(--danger-tint)] px-3 py-2 text-[13px] text-[var(--danger-text)]">
              {twoFaError}
            </p>
          )}
        </section>
      </div>

      {/* Active Sessions */}
      <section className="surface-card p-5 sm:p-6">
        <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">Active Sessions</h2>
        <div className="mt-4 divide-y divide-[var(--ring-subtle)]">
          {sessions.map((s) => {
            const isCurrent = s.id === currentSessionId;
            return (
              <div key={s.id} className="flex flex-col gap-2 py-3 sm:flex-row sm:items-center sm:justify-between">
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="font-mono-tabular text-[13px] font-medium text-[var(--text-primary)]">
                      {s.ip_address ?? 'Direct session'}
                    </span>
                    {isCurrent && <StatusBadge tone="ok" label="Current" />}
                  </div>
                  <p className="mt-0.5 truncate text-[12px] text-[var(--text-muted)]">
                    {s.user_agent ?? 'Unknown client'} · Last seen {new Date(s.last_seen_at).toLocaleString()}
                  </p>
                </div>
                {!isCurrent && (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => void handleRevokeSession(s.id)}
                    className="self-start sm:self-auto"
                  >
                    <Trash2 size={14} aria-hidden="true" />
                    <span>Revoke</span>
                  </Button>
                )}
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}

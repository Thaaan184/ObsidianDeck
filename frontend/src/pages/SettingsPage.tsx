import { useCallback, useEffect, useMemo, useState, type FormEvent } from 'react';
import { Bell, Clock, Globe, HardDrive, ShieldAlert, ShieldCheck, Trash2 } from 'lucide-react';
import { Button } from '../components/ui/Button';
import { CopyButton } from '../components/ui/CopyButton';
import { FormField } from '../components/ui/FormField';
import { SegmentedTabs } from '../components/ui/SegmentedTabs';
import { StatusBadge } from '../components/ui/StatusBadge';
import {
  api,
  ApiError,
  hasGlobalPerm,
  type PublicNetworkEndpoints,
  type SessionEntry,
  type UserProfile,
} from '../lib/api';
import {
  applyThemePreference,
  getThemePreference,
  subscribeThemeSync,
  type ThemePreference,
} from '../lib/theme';
import {
  DEFAULT_TIMEZONE,
  detectBrowserTimezone,
  formatPanelDateTime,
  formatTimezoneBadge,
  getAllTimezoneOptions,
} from '../lib/time';

interface SettingsPageProps {
  user: UserProfile;
  currentTimezone?: string;
  onUserUpdated: (next: UserProfile) => void;
  onEndpointsUpdated: (next: PublicNetworkEndpoints) => void;
}

export function SettingsPage({
  user,
  currentTimezone = DEFAULT_TIMEZONE,
  onUserUpdated,
  onEndpointsUpdated,
}: SettingsPageProps) {
  const [themePref, setThemePref] = useState<ThemePreference>(() => getThemePreference());
  const [systemDark, setSystemDark] = useState(
    () => window.matchMedia('(prefers-color-scheme: dark)').matches,
  );

  const canManageSettings = hasGlobalPerm(user, 'settings.manage');
  const [publicPanelUrl, setPublicPanelUrl] = useState('');
  const [publicJavaAddr, setPublicJavaAddr] = useState('');
  const [publicBedrockAddr, setPublicBedrockAddr] = useState('');
  const [overriddenJavaCount, setOverriddenJavaCount] = useState(0);
  const [overriddenBedrockCount, setOverriddenBedrockCount] = useState(0);
  const [clearServerOverrides, setClearServerOverrides] = useState(false);
  const [idleMinutes, setIdleMinutes] = useState(30);
  const [timezone, setTimezone] = useState(currentTimezone || DEFAULT_TIMEZONE);
  const [tzQuery, setTzQuery] = useState('');
  const [hasCfKey, setHasCfKey] = useState(false);
  const [curseforgeKeyInput, setCurseforgeKeyInput] = useState('');
  const [hasDiscordWebhook, setHasDiscordWebhook] = useState(false);
  const [discordWebhookInput, setDiscordWebhookInput] = useState('');
  const [s3Endpoint, setS3Endpoint] = useState('');
  const [s3Bucket, setS3Bucket] = useState('');
  const [s3Region, setS3Region] = useState('us-east-1');
  const [s3AccessKey, setS3AccessKey] = useState('');
  const [hasS3Secret, setHasS3Secret] = useState(false);
  const [s3SecretInput, setS3SecretInput] = useState('');
  const [s3Configured, setS3Configured] = useState(false);
  const [alertMessage, setAlertMessage] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);
  const [testingAlert, setTestingAlert] = useState(false);
  const [savingAlertsS3, setSavingAlertsS3] = useState(false);
  const [netMessage, setNetMessage] = useState<{ tone: 'ok' | 'err'; text: string } | null>(null);
  const [netSaving, setNetSaving] = useState(false);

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

  const loadPanelSettings = useCallback(async () => {
    if (!canManageSettings) return;
    try {
      const res = await api.panelSettings();
      setPublicPanelUrl(res.settings.public_panel_url);
      setPublicJavaAddr(res.settings.public_java_address);
      setPublicBedrockAddr(res.settings.public_bedrock_address);
      setOverriddenJavaCount(res.settings.overridden_java_server_count ?? 0);
      setOverriddenBedrockCount(res.settings.overridden_bedrock_server_count ?? 0);
      setIdleMinutes(res.settings.session_idle_timeout_minutes);
      setTimezone(res.settings.timezone || DEFAULT_TIMEZONE);
      setHasCfKey(res.settings.has_curseforge_api_key);
      setHasDiscordWebhook(res.settings.has_discord_webhook);
      setS3Endpoint(res.settings.s3_endpoint);
      setS3Bucket(res.settings.s3_bucket);
      setS3Region(res.settings.s3_region || 'us-east-1');
      setS3AccessKey(res.settings.s3_access_key);
      setHasS3Secret(res.settings.has_s3_secret_key);
      setS3Configured(res.settings.s3_configured);
    } catch {
      // Handled gracefully
    }
  }, [canManageSettings]);

  useEffect(() => {
    void loadSessions();
    void loadPanelSettings();
  }, [loadPanelSettings, loadSessions]);

  const handleThemeChange = (next: ThemePreference) => {
    setThemePref(next);
    applyThemePreference(next);
  };

  const allTimezones = useMemo(() => getAllTimezoneOptions(), []);
  const filteredTimezones = useMemo(() => {
    const q = tzQuery.trim().toLowerCase();
    const list = q ? allTimezones.filter((t) => t.searchText.includes(q)) : allTimezones;
    if (timezone && !list.some((t) => t.id === timezone)) {
      const selected = allTimezones.find((t) => t.id === timezone);
      return selected ? [selected, ...list] : list;
    }
    return list;
  }, [allTimezones, timezone, tzQuery]);

  const handleSaveNetworkSettings = async (e: FormEvent) => {
    e.preventDefault();
    setNetMessage(null);
    setNetSaving(true);
    try {
      const payload: {
        public_panel_url: string;
        public_java_address: string;
        public_bedrock_address: string;
        session_idle_timeout_minutes: number;
        timezone: string;
        clear_server_overrides?: boolean;
        curseforge_api_key?: string;
      } = {
        public_panel_url: publicPanelUrl.trim(),
        public_java_address: publicJavaAddr.trim(),
        public_bedrock_address: publicBedrockAddr.trim(),
        session_idle_timeout_minutes: idleMinutes,
        timezone,
        clear_server_overrides: clearServerOverrides,
      };
      if (curseforgeKeyInput.trim().length > 0) {
        payload.curseforge_api_key = curseforgeKeyInput.trim();
      }
      const res = await api.updatePanelSettings(payload);
      setHasCfKey(res.settings.has_curseforge_api_key);
      setTimezone(res.settings.timezone || timezone);
      setOverriddenJavaCount(res.settings.overridden_java_server_count ?? 0);
      setOverriddenBedrockCount(res.settings.overridden_bedrock_server_count ?? 0);
      setClearServerOverrides(false);
      setCurseforgeKeyInput('');
      onEndpointsUpdated(res.endpoints);
      setNetMessage({
        tone: 'ok',
        text: clearServerOverrides
          ? `Global addresses saved dynamically (${formatTimezoneBadge(res.settings.timezone)}) and static server overrides cleared.`
          : `Network endpoints, session timeout, and timezone (${formatTimezoneBadge(res.settings.timezone)}) saved with zero downtime.`,
      });
    } catch (err) {
      setNetMessage({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Unable to update settings.',
      });
    } finally {
      setNetSaving(false);
    }
  };

  const handleSaveAlertsAndS3 = async (e: FormEvent) => {
    e.preventDefault();
    setAlertMessage(null);
    setSavingAlertsS3(true);
    try {
      const payload: Parameters<typeof api.updatePanelSettings>[0] = {
        public_panel_url: publicPanelUrl.trim(),
        public_java_address: publicJavaAddr.trim(),
        public_bedrock_address: publicBedrockAddr.trim(),
        session_idle_timeout_minutes: idleMinutes,
        timezone,
        s3_endpoint: s3Endpoint.trim(),
        s3_bucket: s3Bucket.trim(),
        s3_region: s3Region.trim() || 'us-east-1',
        s3_access_key: s3AccessKey.trim(),
      };
      if (discordWebhookInput.trim().length > 0) {
        payload.discord_webhook_url = discordWebhookInput.trim();
      }
      if (s3SecretInput.trim().length > 0) {
        payload.s3_secret_key = s3SecretInput.trim();
      }
      const res = await api.updatePanelSettings(payload);
      setHasDiscordWebhook(res.settings.has_discord_webhook);
      setDiscordWebhookInput('');
      setHasS3Secret(res.settings.has_s3_secret_key);
      setS3SecretInput('');
      setS3Configured(res.settings.s3_configured);
      onEndpointsUpdated(res.endpoints);
      setAlertMessage({ tone: 'ok', text: 'Discord webhook & S3 storage settings saved.' });
    } catch (err) {
      setAlertMessage({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Unable to save webhook or S3 settings.',
      });
    } finally {
      setSavingAlertsS3(false);
    }
  };

  const handleTestDiscordAlert = async () => {
    setAlertMessage(null);
    setTestingAlert(true);
    try {
      const res = await api.testDiscordAlert(discordWebhookInput);
      setAlertMessage({ tone: 'ok', text: res.message });
    } catch (err) {
      setAlertMessage({
        tone: 'err',
        text: err instanceof ApiError ? err.message : 'Failed sending Discord test alert.',
      });
    } finally {
      setTestingAlert(false);
    }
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
        <h1 className="text-page-title text-[var(--text-primary)]">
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

      {canManageSettings && (
        <section className="surface-card p-5 sm:p-6">
          <div className="flex items-start justify-between gap-3">
            <div>
              <div className="flex items-center gap-2">
                <Globe size={16} className="text-[var(--accent-text)]" aria-hidden="true" />
                <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
                  Network Tunnels, Idle Timeout & CurseForge
                </h2>
              </div>
              <p className="mt-1 text-[13px] text-[var(--text-muted)]">
                Set global player domain/IP addresses stored dynamically in the database with zero downtime for running servers, plus session lock timeout, IANA timezone, and optional CurseForge API key.
              </p>
            </div>
          </div>

          <form onSubmit={handleSaveNetworkSettings} className="mt-5 grid grid-cols-1 gap-4 sm:grid-cols-2">
            <FormField
              label="Public Panel URL"
              placeholder="https://panel.example.com"
              className="font-mono-tabular"
              value={publicPanelUrl}
              onChange={(e) => setPublicPanelUrl(e.target.value)}
            />
            <FormField
              label="Session Inactivity Timeout (minutes)"
              type="number"
              min={5}
              max={1440}
              required
              className="font-mono-tabular"
              value={idleMinutes}
              onChange={(e) => setIdleMinutes(Number.parseInt(e.target.value || '30', 10))}
            />
            <FormField
              label="Default Java Address (port 25565)"
              placeholder="play.example.com"
              className="font-mono-tabular"
              value={publicJavaAddr}
              onChange={(e) => setPublicJavaAddr(e.target.value)}
            />
            <FormField
              label="Default Bedrock Address (UDP 19132)"
              placeholder="bedrock.example.com:19132"
              className="font-mono-tabular"
              value={publicBedrockAddr}
              onChange={(e) => setPublicBedrockAddr(e.target.value)}
            />

            <div className="sm:col-span-2 rounded-[10px] bg-[var(--bg-elevated)] p-3.5 shadow-[inset_0_0_0_1px_var(--ring-subtle)] space-y-2">
              {overriddenJavaCount === 0 && overriddenBedrockCount === 0 ? (
                <p className="text-[12.5px] text-[var(--text-muted)]">
                  All servers dynamically inherit these global addresses (port <code className="font-mono-tabular text-[var(--text-primary)]">25565</code> uses the exact Java address; other ports automatically append <code className="font-mono-tabular text-[var(--text-primary)]">:port</code>).
                </p>
              ) : (
                <>
                  <p className="text-[12.5px] text-[var(--text-primary)]">
                    <strong className="font-semibold">
                      {overriddenJavaCount} Java / {overriddenBedrockCount} Bedrock
                    </strong>{' '}
                    server(s) currently have a custom per-server override and will ignore global updates.
                  </p>
                  <label className="flex items-center gap-2 text-[12.5px] text-[var(--text-muted)]">
                    <input
                      type="checkbox"
                      checked={clearServerOverrides}
                      onChange={(e) => setClearServerOverrides(e.target.checked)}
                      className="h-4 w-4 accent-[var(--accent)]"
                    />
                    <span>
                      Clear static per-server overrides on save so all servers inherit these addresses dynamically
                    </span>
                  </label>
                </>
              )}
            </div>

            <div className="sm:col-span-2 rounded-[10px] bg-[var(--bg-elevated)] p-4 shadow-[inset_0_0_0_1px_var(--ring-subtle)] space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <Clock size={15} className="text-[var(--accent-text)]" aria-hidden="true" />
                  <label htmlFor="panel-timezone-select" className="text-[13px] font-[600] text-[var(--text-primary)]">
                    Panel Timezone (IANA Time Zone Database)
                  </label>
                </div>
                <span className="font-mono-tabular rounded-[6px] bg-[var(--bg-surface)] px-2 py-0.5 text-[11.5px] font-medium text-[var(--accent-text)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]">
                  {formatTimezoneBadge(timezone)}
                </span>
              </div>

              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-[200px_1fr]">
                <input
                  type="search"
                  aria-label="Filter IANA timezones"
                  placeholder="Filter city or UTC+7..."
                  value={tzQuery}
                  onChange={(e) => setTzQuery(e.target.value)}
                  className="min-h-[44px] sm:min-h-[38px] w-full rounded-[8px] bg-[var(--bg-surface)] px-3 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
                />
                <select
                  id="panel-timezone-select"
                  value={timezone}
                  onChange={(e) => setTimezone(e.target.value)}
                  className="font-mono-tabular min-h-[44px] sm:min-h-[38px] w-full rounded-[8px] bg-[var(--bg-surface)] px-3 text-[13px] text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
                >
                  {filteredTimezones.map((tz) => (
                    <option key={tz.id} value={tz.id}>
                      {tz.label}
                    </option>
                  ))}
                </select>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2 text-[12px] text-[var(--text-muted)]">
                <span>
                  Current time:{' '}
                  <strong className="font-mono-tabular text-[var(--text-primary)]">
                    {formatPanelDateTime(new Date().toISOString(), timezone)}
                  </strong>
                </span>
                <div className="flex flex-wrap gap-1.5">
                  <button
                    type="button"
                    onClick={() => {
                      setTimezone(DEFAULT_TIMEZONE);
                      setTzQuery('');
                    }}
                    className="rounded-[6px] bg-[var(--bg-surface)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:shadow-[inset_0_0_0_1px_var(--ring-hover)]"
                  >
                    Jakarta Time (UTC+07:00)
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setTimezone(detectBrowserTimezone());
                      setTzQuery('');
                    }}
                    className="rounded-[6px] bg-[var(--bg-surface)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:shadow-[inset_0_0_0_1px_var(--ring-hover)]"
                  >
                    Use Browser Timezone
                  </button>
                </div>
              </div>
              <p className="text-[11.5px] text-[var(--text-muted)]">
                Applies to live console timestamps, automated backup schedules, audit logs, and newly started Minecraft containers.
              </p>
            </div>

            <div className="sm:col-span-2">
              <div className="flex items-center justify-between gap-2 pb-1.5">
                <label htmlFor="cf-api-key" className="text-[13px] font-[550] text-[var(--text-primary)]">
                  CurseForge API Key (optional)
                </label>
                <StatusBadge
                  tone={hasCfKey ? 'ok' : 'neutral'}
                  label={hasCfKey ? 'Configured' : 'Not set'}
                />
              </div>
              <input
                id="cf-api-key"
                type="password"
                autoComplete="off"
                placeholder={hasCfKey ? 'Leave blank to keep existing API key' : 'Paste x-api-key from console.curseforge.com'}
                value={curseforgeKeyInput}
                onChange={(e) => setCurseforgeKeyInput(e.target.value)}
                className="font-mono-tabular min-h-[44px] sm:min-h-[38px] w-full rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
              />
            </div>

            {netMessage && (
              <div className="sm:col-span-2">
                <p
                  role="status"
                  className={`rounded-[8px] px-3 py-2 text-[13px] font-medium ${
                    netMessage.tone === 'ok'
                      ? 'bg-[var(--accent-tint)] text-[var(--accent-text)]'
                      : 'bg-[var(--danger-tint)] text-[var(--danger-text)]'
                  }`}
                >
                  {netMessage.text}
                </p>
              </div>
            )}

            <div className="sm:col-span-2 flex justify-end">
              <Button type="submit" variant="primary" loading={netSaving}>
                Save network & security settings
              </Button>
            </div>
          </form>
        </section>
      )}

      {canManageSettings && (
        <section className="surface-card p-5 sm:p-6">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div>
              <div className="flex items-center gap-2">
                <Bell size={16} className="text-[var(--accent-text)]" aria-hidden="true" />
                <h2 className="text-[15px] font-semibold text-[var(--text-primary)]">
                  Discord Webhook Alerts & Offsite S3 Storage
                </h2>
              </div>
              <p className="mt-1 text-[13px] text-[var(--text-muted)]">
                Send real-time Discord notifications on crashes, power transitions, and backups, and configure an S3 or Cloudflare R2 bucket for offsite snapshot sync.
              </p>
            </div>
            <div className="flex items-center gap-2">
              <StatusBadge
                tone={hasDiscordWebhook ? 'ok' : 'neutral'}
                label={hasDiscordWebhook ? 'Webhook Ready' : 'No Webhook'}
              />
              <StatusBadge
                tone={s3Configured ? 'ok' : 'neutral'}
                label={s3Configured ? 'S3 Connected' : 'Local Only'}
              />
            </div>
          </div>

          <form onSubmit={handleSaveAlertsAndS3} className="mt-5 grid grid-cols-1 gap-4 sm:grid-cols-2">
            <div className="sm:col-span-2">
              <div className="flex items-center justify-between gap-2 pb-1.5">
                <label htmlFor="discord-webhook-url" className="text-[13px] font-[550] text-[var(--text-primary)]">
                  Discord Webhook URL
                </label>
                <span className="text-[12px] text-[var(--text-muted)]">
                  {hasDiscordWebhook ? 'Configured (paste to replace)' : 'Optional'}
                </span>
              </div>
              <input
                id="discord-webhook-url"
                type="password"
                autoComplete="off"
                placeholder={
                  hasDiscordWebhook
                    ? 'Leave blank to keep existing webhook URL'
                    : 'https://discord.com/api/webhooks/...'
                }
                value={discordWebhookInput}
                onChange={(e) => setDiscordWebhookInput(e.target.value)}
                className="font-mono-tabular min-h-[44px] sm:min-h-[38px] w-full rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
              />
            </div>

            <div className="sm:col-span-2 mt-1 flex items-center gap-2 text-[13px] font-semibold text-[var(--text-primary)]">
              <HardDrive size={14} className="text-[var(--accent-text)]" aria-hidden="true" />
              <span>S3-Compatible Object Storage (AWS S3 / Cloudflare R2 / MinIO)</span>
            </div>

            <FormField
              label="S3 Endpoint URL"
              placeholder="https://<account-id>.r2.cloudflarestorage.com"
              className="font-mono-tabular"
              value={s3Endpoint}
              onChange={(e) => setS3Endpoint(e.target.value)}
            />
            <FormField
              label="Bucket Name"
              placeholder="obsidiandeck-backups"
              className="font-mono-tabular"
              value={s3Bucket}
              onChange={(e) => setS3Bucket(e.target.value)}
            />
            <FormField
              label="Region"
              placeholder="auto"
              className="font-mono-tabular"
              value={s3Region}
              onChange={(e) => setS3Region(e.target.value)}
            />
            <FormField
              label="Access Key ID"
              placeholder="Access key"
              className="font-mono-tabular"
              value={s3AccessKey}
              onChange={(e) => setS3AccessKey(e.target.value)}
            />

            <div className="sm:col-span-2">
              <div className="flex items-center justify-between gap-2 pb-1.5">
                <label htmlFor="s3-secret-key" className="text-[13px] font-[550] text-[var(--text-primary)]">
                  S3 Secret Access Key
                </label>
                <StatusBadge
                  tone={hasS3Secret ? 'ok' : 'neutral'}
                  label={hasS3Secret ? 'Saved' : 'Not set'}
                />
              </div>
              <input
                id="s3-secret-key"
                type="password"
                autoComplete="off"
                placeholder={hasS3Secret ? 'Leave blank to keep existing secret key' : 'Paste secret access key'}
                value={s3SecretInput}
                onChange={(e) => setS3SecretInput(e.target.value)}
                className="font-mono-tabular min-h-[44px] sm:min-h-[38px] w-full rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
              />
            </div>

            {alertMessage && (
              <div className="sm:col-span-2">
                <p
                  role="status"
                  className={`rounded-[8px] px-3 py-2 text-[13px] font-medium ${
                    alertMessage.tone === 'ok'
                      ? 'bg-[var(--accent-tint)] text-[var(--accent-text)]'
                      : 'bg-[var(--danger-tint)] text-[var(--danger-text)]'
                  }`}
                >
                  {alertMessage.text}
                </p>
              </div>
            )}

            <div className="sm:col-span-2 flex flex-wrap justify-end gap-2">
              <Button
                type="button"
                variant="secondary"
                loading={testingAlert}
                onClick={() => void handleTestDiscordAlert()}
              >
                Send test Discord alert
              </Button>
              <Button type="submit" variant="primary" loading={savingAlertsS3}>
                Save Discord & S3 settings
              </Button>
            </div>
          </form>
        </section>
      )}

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
                    <CopyButton value={enrollData.secret} label="Copy 2FA secret" compact />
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
                <CopyButton value={recoveryCodes.join('\n')} label="Copy all codes" />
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
                    {s.user_agent ?? 'Unknown client'} · Last seen{' '}
                    {formatPanelDateTime(s.last_seen_at, timezone)}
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

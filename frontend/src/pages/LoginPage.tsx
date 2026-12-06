import { useEffect, useState, type FormEvent } from 'react';
import { Moon, ShieldCheck, Sun, Terminal } from 'lucide-react';
import { AnimatePresence, motion } from 'motion/react';
import { BrandMark } from '../components/BrandMark';
import { Button } from '../components/ui/Button';
import { CopyButton } from '../components/ui/CopyButton';
import { FormField } from '../components/ui/FormField';
import { api, ApiError, type UserProfile } from '../lib/api';
import {
  getResolvedTheme,
  getThemePreference,
  subscribeThemeSync,
  toggleThemeQuick,
  type ThemePreference,
} from '../lib/theme';

interface LoginPageProps {
  initialized: boolean;
  version: string;
  notice?: string | null;
  onSuccess: (user: UserProfile) => void;
}

const CLI_INIT_COMMAND =
  'docker exec -it obsidiandeck obsidiandeck-server create-owner --username admin --password "YourStrongPassword"';

export function LoginPage({ initialized, version, notice, onSuccess }: LoginPageProps) {
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [challengeToken, setChallengeToken] = useState<string | null>(null);
  const [twoFaCode, setTwoFaCode] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [themePref, setThemePref] = useState<ThemePreference>(() => getThemePreference());

  useEffect(() => subscribeThemeSync(setThemePref), []);
  const isDark = getResolvedTheme(themePref) === 'dark';

  const handlePasswordSubmit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setSubmitting(true);
    try {
      const res = await api.login({ username: username.trim(), password });
      if (res.requires_2fa && res.challenge_token) {
        setChallengeToken(res.challenge_token);
        setTwoFaCode('');
      } else if (res.user) {
        onSuccess(res.user);
      }
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Sign-in failed.');
    } finally {
      setSubmitting(false);
    }
  };

  const handleTwoFaSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!challengeToken) return;
    setError(null);
    setSubmitting(true);
    try {
      const res = await api.verifyTwoFa({
        challenge_token: challengeToken,
        code: twoFaCode.trim(),
      });
      onSuccess(res.user);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Verification failed.');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="min-h-dvh bg-[var(--bg-canvas)] lg:grid lg:grid-cols-[1.15fr_0.85fr]">
      {/* Atmospheric editorial showcase column */}
      <aside className="obsidian-silk-stage relative flex flex-col justify-between overflow-hidden p-6 sm:p-10 lg:p-12 shadow-[inset_0_-1px_0_0_var(--ring-subtle)] lg:shadow-[inset_-1px_0_0_0_var(--ring-subtle)]">
        <div aria-hidden="true" className="obsidian-silk-grain pointer-events-none absolute inset-0" />

        <div className="relative z-10 flex items-center justify-between">
          <BrandMark />
          <button
            type="button"
            onClick={() => setThemePref(toggleThemeQuick())}
            aria-label={isDark ? 'Switch to light theme' : 'Switch to dark theme'}
            className="inline-flex min-h-[44px] min-w-[44px] sm:min-h-[34px] sm:min-w-[34px] items-center justify-center rounded-[8px] bg-[var(--bg-surface)] text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:text-[var(--text-primary)] lg:hidden"
          >
            {isDark ? <Sun size={16} aria-hidden="true" /> : <Moon size={16} aria-hidden="true" />}
          </button>
        </div>

        <motion.div
          initial={{ opacity: 0, y: 12 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.45, ease: [0.16, 1, 0.3, 1] }}
          className="relative z-10 my-10 max-w-[36ch] lg:my-0"
        >
          <h1 className="text-display text-[var(--text-primary)]">
            Control every world from one obsidian deck.
          </h1>
          <p className="mt-4 max-w-[42ch] text-[15px] leading-relaxed text-[var(--text-muted)]">
            Live console streaming, mod & plugin management, and instant server provisioning in one fast panel.
          </p>
        </motion.div>

        <div className="relative z-10 flex flex-wrap items-center gap-x-5 gap-y-2 text-[12px] text-[var(--text-muted)]">
          <span className="font-mono-tabular text-[var(--accent-text)]">v{version}</span>
          <span>Minecraft Java Panel</span>
        </div>
      </aside>

      {/* Sign-in workspace column */}
      <main className="flex flex-col justify-between p-6 sm:p-10 lg:p-12">
        <div className="hidden justify-end lg:flex">
          <button
            type="button"
            onClick={() => setThemePref(toggleThemeQuick())}
            aria-label={isDark ? 'Switch to light theme' : 'Switch to dark theme'}
            className="inline-flex min-h-[34px] min-w-[34px] items-center justify-center rounded-[8px] bg-[var(--bg-surface)] text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:text-[var(--text-primary)]"
          >
            {isDark ? <Sun size={16} aria-hidden="true" /> : <Moon size={16} aria-hidden="true" />}
          </button>
        </div>

        <div className="mx-auto my-auto w-full max-w-[390px] py-8">
          {notice && (
            <div
              role="status"
              className="mb-4 rounded-[10px] bg-[var(--warn-tint)] px-3.5 py-2.5 text-[13px] font-medium text-[var(--warn-text)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
            >
              {notice}
            </div>
          )}
          {!initialized && (
            <div className="surface-card mb-6 p-4 shadow-[inset_0_0_0_1px_var(--ring-hover)]">
              <div className="flex items-start gap-2.5">
                <Terminal size={16} className="mt-0.5 shrink-0 text-[var(--warn-text)]" aria-hidden="true" />
                <div className="min-w-0 flex-1 space-y-2">
                  <p className="text-[13px] font-semibold text-[var(--text-primary)]">
                    Owner initialization via host CLI
                  </p>
                  <p className="text-[12px] leading-relaxed text-[var(--text-muted)]">
                    Public web registration is disabled. Create the root Owner account directly from your VPS shell:
                  </p>
                  <pre className="overflow-x-auto rounded-[8px] bg-[var(--bg-console)] p-2.5 text-[11px] text-[#e4e4e7]">
                    <code>{CLI_INIT_COMMAND}</code>
                  </pre>
                  <CopyButton value={CLI_INIT_COMMAND} label="Copy CLI command" />
                </div>
              </div>
            </div>
          )}

          <div className="surface-card p-6 sm:p-8">
            <AnimatePresence mode="wait" initial={false}>
              {!challengeToken ? (
                <motion.div
                  key="password-step"
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -6 }}
                  transition={{ duration: 0.2, ease: [0.16, 1, 0.3, 1] }}
                >
                  <h2 className="text-[22px] font-[650] tracking-[-0.025em] text-[var(--text-primary)]">
                    Sign in
                  </h2>
                  <p className="mt-1.5 text-[14px] text-[var(--text-muted)]">
                    Authenticate with your ObsidianDeck credentials.
                  </p>

                  <form onSubmit={handlePasswordSubmit} className="mt-6 space-y-4">
                    <FormField
                      label="Username"
                      name="username"
                      autoComplete="username"
                      required
                      placeholder="Your username"
                      value={username}
                      onChange={(e) => setUsername(e.target.value)}
                    />

                    <FormField
                      label="Password"
                      name="password"
                      type="password"
                      autoComplete="current-password"
                      required
                      placeholder="Your password"
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                    />

                    {error && (
                      <div
                        role="alert"
                        className="rounded-[8px] bg-[var(--danger-tint)] px-3.5 py-2.5 text-[13px] font-medium text-[var(--danger-text)]"
                      >
                        {error}
                      </div>
                    )}

                    <Button type="submit" variant="primary" loading={submitting} className="w-full">
                      Sign in
                    </Button>
                  </form>
                </motion.div>
              ) : (
                <motion.div
                  key="twofa-step"
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -6 }}
                  transition={{ duration: 0.2, ease: [0.16, 1, 0.3, 1] }}
                >
                  <div className="inline-flex h-10 w-10 items-center justify-center rounded-[10px] bg-[var(--accent-tint)] text-[var(--accent-text)]">
                    <ShieldCheck size={20} aria-hidden="true" />
                  </div>
                  <h2 className="mt-4 text-[20px] font-[650] tracking-[-0.025em] text-[var(--text-primary)]">
                    Two-factor verification
                  </h2>
                  <p className="mt-1.5 text-[14px] text-[var(--text-muted)]">
                    Enter the 6-digit code from your authenticator app or a single-use recovery code.
                  </p>

                  <form onSubmit={handleTwoFaSubmit} className="mt-5 space-y-4">
                    <FormField
                      label="Verification code"
                      name="code"
                      autoComplete="one-time-code"
                      required
                      placeholder="123456 or ABCD-EFGH"
                      className="font-mono-tabular tracking-wider"
                      value={twoFaCode}
                      onChange={(e) => setTwoFaCode(e.target.value)}
                    />

                    {error && (
                      <div
                        role="alert"
                        className="rounded-[8px] bg-[var(--danger-tint)] px-3.5 py-2.5 text-[13px] font-medium text-[var(--danger-text)]"
                      >
                        {error}
                      </div>
                    )}

                    <div className="flex flex-col gap-2 sm:flex-row">
                      <Button
                        type="button"
                        variant="secondary"
                        className="sm:flex-1"
                        onClick={() => {
                          setChallengeToken(null);
                          setError(null);
                        }}
                      >
                        Back
                      </Button>
                      <Button type="submit" variant="primary" loading={submitting} className="sm:flex-1">
                        Verify
                      </Button>
                    </div>
                  </form>
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        </div>

        <p className="text-center text-[12px] text-[var(--text-muted)] lg:text-right">
          Argon2id + HttpOnly session protection
        </p>
      </main>
    </div>
  );
}

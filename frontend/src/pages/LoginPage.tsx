import { useState, type FormEvent } from 'react';
import { Moon, ShieldCheck, Sun } from 'lucide-react';
import { BrandMark } from '../components/BrandMark';
import { Button } from '../components/ui/Button';
import { FormField } from '../components/ui/FormField';
import { api, ApiError, type UserProfile } from '../lib/api';
import { getResolvedTheme, getThemePreference, toggleThemeQuick, type ThemePreference } from '../lib/theme';

interface LoginPageProps {
  onSuccess: (user: UserProfile) => void;
}

export function LoginPage({ onSuccess }: LoginPageProps) {
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [challengeToken, setChallengeToken] = useState<string | null>(null);
  const [twoFaCode, setTwoFaCode] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [themePref, setThemePref] = useState<ThemePreference>(() => getThemePreference());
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
    <div className="flex min-h-dvh flex-col justify-between px-4 py-6 sm:px-6">
      <header className="mx-auto flex w-full max-w-[400px] items-center justify-between">
        <BrandMark />
        <button
          type="button"
          onClick={() => setThemePref(toggleThemeQuick())}
          aria-label={isDark ? 'Switch to light theme' : 'Switch to dark theme'}
          className="inline-flex min-h-[44px] min-w-[44px] sm:min-h-[36px] sm:min-w-[36px] items-center justify-center rounded-[8px] bg-[var(--bg-surface)] text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] hover:text-[var(--text-primary)]"
        >
          {isDark ? <Sun size={16} aria-hidden="true" /> : <Moon size={16} aria-hidden="true" />}
        </button>
      </header>

      <main className="mx-auto my-8 w-full max-w-[400px]">
        <div className="surface-card p-6 sm:p-8">
          {!challengeToken ? (
            <>
              <h1 className="text-[22px] font-bold tracking-[-0.025em] text-[var(--text-primary)]">
                Sign in to ObsidianDeck
              </h1>
              <p className="mt-1.5 text-[14px] text-[var(--text-muted)]">
                Enter your panel credentials to manage servers and host resources.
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
            </>
          ) : (
            <>
              <div className="inline-flex h-10 w-10 items-center justify-center rounded-[10px] bg-[var(--accent-tint)] text-[var(--accent-text)]">
                <ShieldCheck size={20} aria-hidden="true" />
              </div>
              <h1 className="mt-4 text-[20px] font-bold tracking-[-0.02em] text-[var(--text-primary)]">
                Two-factor verification
              </h1>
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
            </>
          )}
        </div>
      </main>

      <footer className="mx-auto w-full max-w-[400px] text-center text-[12px] text-[var(--text-muted)]">
        Argon2id + HttpOnly session protection
      </footer>
    </div>
  );
}

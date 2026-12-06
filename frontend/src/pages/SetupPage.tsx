import { useState, type FormEvent } from 'react';
import { BrandMark } from '../components/BrandMark';
import { Button } from '../components/ui/Button';
import { FormField } from '../components/ui/FormField';
import { api, ApiError, type UserProfile } from '../lib/api';
import { getResolvedTheme, getThemePreference, toggleThemeQuick, type ThemePreference } from '../lib/theme';
import { Moon, Sun } from 'lucide-react';

interface SetupPageProps {
  onComplete: (user: UserProfile) => void;
}

export function SetupPage({ onComplete }: SetupPageProps) {
  const [username, setUsername] = useState('');
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [themePref, setThemePref] = useState<ThemePreference>(() => getThemePreference());
  const isDark = getResolvedTheme(themePref) === 'dark';

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);

    if (password.length < 10) {
      setError('Password must be at least 10 characters.');
      return;
    }
    if (password !== confirmPassword) {
      setError('Passwords do not match.');
      return;
    }

    setSubmitting(true);
    try {
      const res = await api.setupOwner({
        username: username.trim(),
        email: email.trim() || undefined,
        password,
      });
      onComplete(res.user);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : 'Unable to initialize Owner account.');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="flex min-h-dvh flex-col justify-between px-4 py-6 sm:px-6">
      <header className="mx-auto flex w-full max-w-[440px] items-center justify-between">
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

      <main className="mx-auto my-8 w-full max-w-[440px]">
        <div className="surface-card p-6 sm:p-8">
          <h1 className="text-[22px] font-bold tracking-[-0.025em] text-[var(--text-primary)]">
            Create the Owner account
          </h1>
          <p className="mt-1.5 text-[14px] leading-relaxed text-[var(--text-muted)]">
            This account holds permanent root access over ObsidianDeck and cannot be deleted by Sub-Admins.
          </p>

          <form onSubmit={handleSubmit} className="mt-6 space-y-4">
            <FormField
              label="Username"
              name="username"
              autoComplete="username"
              required
              minLength={3}
              maxLength={32}
              placeholder="admin"
              value={username}
              onChange={(e) => setUsername(e.target.value)}
              hint="3 to 32 characters: letters, numbers, underscores, or hyphens."
            />

            <FormField
              label="Email (optional)"
              name="email"
              type="email"
              autoComplete="email"
              placeholder="owner@domain.local"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
            />

            <FormField
              label="Password"
              name="password"
              type="password"
              autoComplete="new-password"
              required
              minLength={10}
              placeholder="Minimum 10 characters"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              hint={
                password.length > 0 && password.length < 10
                  ? `${10 - password.length} more characters required`
                  : 'Minimum 10 characters. Hashed with Argon2id.'
              }
            />

            <FormField
              label="Confirm password"
              name="confirm_password"
              type="password"
              autoComplete="new-password"
              required
              placeholder="Re-enter password"
              value={confirmPassword}
              onChange={(e) => setConfirmPassword(e.target.value)}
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
              Initialize ObsidianDeck
            </Button>
          </form>
        </div>
      </main>

      <footer className="mx-auto w-full max-w-[440px] text-center text-[12px] text-[var(--text-muted)]">
        Single-host Minecraft Java control plane
      </footer>
    </div>
  );
}

import { useCallback, useEffect, useState } from 'react';
import { AppShell, type NavRoute } from './components/AppShell';
import { ErrorState, LoadingSkeleton } from './components/ui/StateViews';
import { api, ApiError, hasGlobalPerm, type HostTelemetry, type UserProfile } from './lib/api';
import { LoginPage } from './pages/LoginPage';
import { ServersPage } from './pages/ServersPage';
import { SettingsPage } from './pages/SettingsPage';
import { SetupPage } from './pages/SetupPage';
import { SystemPage } from './pages/SystemPage';
import { UsersPage } from './pages/UsersPage';

type BootState =
  | { kind: 'loading' }
  | { kind: 'error'; message: string }
  | { kind: 'setup' }
  | { kind: 'login' }
  | { kind: 'ready'; user: UserProfile };

export function App() {
  const [boot, setBoot] = useState<BootState>({ kind: 'loading' });
  const [route, setRoute] = useState<NavRoute>('servers');
  const [dockerInfo, setDockerInfo] = useState<HostTelemetry['docker'] | null>(null);

  const bootstrap = useCallback(async () => {
    setBoot({ kind: 'loading' });
    try {
      const health = await api.health();
      if (!health.initialized) {
        setBoot({ kind: 'setup' });
        return;
      }
      try {
        const user = await api.me();
        setBoot({ kind: 'ready', user });
      } catch (err) {
        if (err instanceof ApiError && err.status === 401) {
          setBoot({ kind: 'login' });
          return;
        }
        throw err;
      }
    } catch (err) {
      setBoot({
        kind: 'error',
        message: err instanceof ApiError ? err.message : 'Unable to reach ObsidianDeck backend.',
      });
    }
  }, []);

  useEffect(() => {
    void bootstrap();
  }, [bootstrap]);

  const handleHostUpdate = useCallback((host: HostTelemetry) => {
    setDockerInfo(host.docker);
  }, []);

  const handleLogout = useCallback(async () => {
    try {
      await api.logout();
    } finally {
      setBoot({ kind: 'login' });
      setRoute('servers');
    }
  }, []);

  if (boot.kind === 'loading') {
    return (
      <main className="mx-auto flex min-h-dvh max-w-[520px] items-center px-4">
        <div className="w-full">
          <LoadingSkeleton label="Connecting to ObsidianDeck control plane..." rows={3} />
        </div>
      </main>
    );
  }

  if (boot.kind === 'error') {
    return (
      <main className="mx-auto flex min-h-dvh max-w-[520px] items-center px-4">
        <div className="w-full">
          <ErrorState
            title="Control plane unreachable"
            message={boot.message}
            onRetry={() => void bootstrap()}
          />
        </div>
      </main>
    );
  }

  if (boot.kind === 'setup') {
    return <SetupPage onComplete={(user) => setBoot({ kind: 'ready', user })} />;
  }

  if (boot.kind === 'login') {
    return <LoginPage onSuccess={(user) => setBoot({ kind: 'ready', user })} />;
  }

  const effectiveRoute =
    route === 'users' && !hasGlobalPerm(boot.user, 'users.manage') ? 'servers' : route;

  return (
    <AppShell
      user={boot.user}
      route={effectiveRoute}
      onNavigate={setRoute}
      onLogout={handleLogout}
      dockerInfo={dockerInfo}
    >
      {effectiveRoute === 'servers' && <ServersPage onHostUpdate={handleHostUpdate} />}
      {effectiveRoute === 'system' && (
        <SystemPage currentUser={boot.user} onHostUpdate={handleHostUpdate} />
      )}
      {effectiveRoute === 'users' && <UsersPage currentUser={boot.user} />}
      {effectiveRoute === 'settings' && (
        <SettingsPage
          user={boot.user}
          onUserUpdated={(next) => setBoot({ kind: 'ready', user: next })}
        />
      )}
    </AppShell>
  );
}

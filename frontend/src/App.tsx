import { useCallback, useEffect, useRef, useState } from 'react';
import { AnimatePresence, MotionConfig, motion } from 'motion/react';
import { AppShell, type NavRoute } from './components/AppShell';
import { ErrorState, LoadingSkeleton } from './components/ui/StateViews';
import {
  api,
  ApiError,
  hasGlobalPerm,
  setUnauthorizedHandler,
  type HostTelemetry,
  type PublicNetworkEndpoints,
  type ServerSummary,
  type UserProfile,
} from './lib/api';
import { LoginPage } from './pages/LoginPage';
import { ServerDetailPage } from './pages/ServerDetailPage';
import { ServersPage } from './pages/ServersPage';
import { SettingsPage } from './pages/SettingsPage';
import { SystemPage } from './pages/SystemPage';
import { UsersPage } from './pages/UsersPage';
import { DEFAULT_TIMEZONE } from './lib/time';

type BootState =
  | { kind: 'loading' }
  | { kind: 'error'; message: string }
  | { kind: 'login'; initialized: boolean; version: string }
  | { kind: 'ready'; user: UserProfile };

export function App() {
  const [boot, setBoot] = useState<BootState>({ kind: 'loading' });
  const [authNotice, setAuthNotice] = useState<string | null>(null);
  const [route, setRoute] = useState<NavRoute>('servers');
  const [selectedServerId, setSelectedServerId] = useState<string | null>(null);
  const [selectedServerName, setSelectedServerName] = useState<string | null>(null);
  const [servers, setServers] = useState<ServerSummary[]>([]);
  const [dockerInfo, setDockerInfo] = useState<HostTelemetry['docker'] | null>(null);
  const [networkEndpoints, setNetworkEndpoints] = useState<PublicNetworkEndpoints | null>(null);
  const [idleWarningSeconds, setIdleWarningSeconds] = useState<number | null>(null);
  const lastActivityRef = useRef<number>(Date.now());

  const loadEndpoints = useCallback(async () => {
    try {
      const res = await api.publicEndpoints();
      setNetworkEndpoints(res.endpoints);
    } catch {
      // Ignore endpoint lookup error; falls back cleanly to hostnames
    }
  }, []);

  const bootstrap = useCallback(async () => {
    setBoot({ kind: 'loading' });
    try {
      const health = await api.health();
      if (!health.initialized) {
        setBoot({ kind: 'login', initialized: false, version: health.version });
        return;
      }
      try {
        const user = await api.me();
        lastActivityRef.current = Date.now();
        setBoot({ kind: 'ready', user });
        void loadEndpoints();
      } catch (err) {
        if (err instanceof ApiError && err.status === 401) {
          setBoot({ kind: 'login', initialized: true, version: health.version });
          return;
        }
        throw err;
      }
    } catch (err) {
      setBoot({
        kind: 'error',
        message: err instanceof ApiError ? err.message : 'Unable to reach ObsidianDeck control plane.',
      });
    }
  }, [loadEndpoints]);

  useEffect(() => {
    void bootstrap();
  }, [bootstrap]);

  const handleHostUpdate = useCallback((host: HostTelemetry) => {
    setDockerInfo(host.docker ?? null);
  }, []);

  const handleLogout = useCallback(async (notice?: string) => {
    try {
      await api.logout();
    } catch {
      // Ignore logout failure when session already expired
    } finally {
      setSelectedServerId(null);
      setSelectedServerName(null);
      setIdleWarningSeconds(null);
      setNetworkEndpoints(null);
      setAuthNotice(notice ?? null);
      setBoot({ kind: 'login', initialized: true, version: '0.1.0' });
      setRoute('servers');
    }
  }, []);

  useEffect(() => {
    setUnauthorizedHandler((msg) => {
      void handleLogout(msg || 'Session timed out due to inactivity.');
    });
    return () => setUnauthorizedHandler(null);
  }, [handleLogout]);

  useEffect(() => {
    if (boot.kind !== 'ready') return;
    const timeoutMinutes = networkEndpoints?.session_idle_timeout_minutes ?? 30;
    const timeoutMs = timeoutMinutes * 60_000;
    const warningMs = Math.min(120_000, Math.floor(timeoutMs / 4));

    let lastRecorded = 0;
    const markActive = () => {
      const now = Date.now();
      if (now - lastRecorded > 1000) {
        lastRecorded = now;
        lastActivityRef.current = now;
        setIdleWarningSeconds(null);
      }
    };

    const events = ['pointerdown', 'keydown', 'scroll', 'touchstart'] as const;
    for (const ev of events) {
      window.addEventListener(ev, markActive, { passive: true, capture: true });
    }

    const interval = window.setInterval(() => {
      const elapsed = Date.now() - lastActivityRef.current;
      const remaining = timeoutMs - elapsed;
      if (remaining <= 0) {
        window.clearInterval(interval);
        void handleLogout(`Signed out automatically after ${timeoutMinutes} minutes of inactivity.`);
      } else if (remaining <= warningMs) {
        setIdleWarningSeconds(Math.ceil(remaining / 1000));
      } else {
        setIdleWarningSeconds(null);
      }
    }, 1000);

    return () => {
      for (const ev of events) {
        window.removeEventListener(ev, markActive, { capture: true });
      }
      window.clearInterval(interval);
    };
  }, [boot.kind, handleLogout, networkEndpoints?.session_idle_timeout_minutes]);

  const extendSession = useCallback(() => {
    lastActivityRef.current = Date.now();
    setIdleWarningSeconds(null);
    void api.me();
  }, []);

  return (
    <MotionConfig reducedMotion="user">
      {boot.kind === 'loading' ? (
        <main className="mx-auto flex min-h-dvh max-w-[520px] items-center px-4">
          <div className="w-full">
            <LoadingSkeleton label="Connecting to ObsidianDeck..." rows={3} />
          </div>
        </main>
      ) : boot.kind === 'error' ? (
        <main className="mx-auto flex min-h-dvh max-w-[520px] items-center px-4">
          <div className="w-full">
            <ErrorState
              title="Panel unreachable"
              message={boot.message}
              onRetry={() => void bootstrap()}
            />
          </div>
        </main>
      ) : boot.kind === 'login' ? (
        <LoginPage
          initialized={boot.initialized}
          version={boot.version}
          notice={authNotice}
          onSuccess={(user) => {
            lastActivityRef.current = Date.now();
            setAuthNotice(null);
            setBoot({ kind: 'ready', user });
            void loadEndpoints();
          }}
        />
      ) : (
        (() => {
          const effectiveRoute =
            (route === 'users' && !hasGlobalPerm(boot.user, 'users.manage')) ||
            (route === 'system' && boot.user.role !== 'owner')
              ? 'servers'
              : route;
          const viewKey =
            effectiveRoute === 'servers' && selectedServerId
              ? `server-${selectedServerId}`
              : effectiveRoute;

          return (
            <AppShell
              user={boot.user}
              route={effectiveRoute}
              breadcrumbDetail={effectiveRoute === 'servers' ? selectedServerName : null}
              servers={servers}
              onSelectServer={(id) => {
                setRoute('servers');
                setSelectedServerId(id);
              }}
              onNavigate={(next) => {
                setRoute(next);
                if (next !== 'servers' || selectedServerId) {
                  setSelectedServerId(null);
                  setSelectedServerName(null);
                }
              }}
              onLogout={() => handleLogout()}
              dockerInfo={dockerInfo}
              idleWarningSeconds={idleWarningSeconds}
              onExtendSession={extendSession}
            >
              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={viewKey}
                  className="min-w-0 overflow-x-clip"
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.18, ease: [0.16, 1, 0.3, 1] }}
                >
                  {effectiveRoute === 'servers' && selectedServerId ? (
                    <ServerDetailPage
                      serverId={selectedServerId}
                      currentUser={boot.user}
                      networkEndpoints={networkEndpoints}
                      onBack={() => {
                        setSelectedServerId(null);
                        setSelectedServerName(null);
                      }}
                      onTitleChange={setSelectedServerName}
                      onDeleted={() => {
                        setSelectedServerId(null);
                        setSelectedServerName(null);
                      }}
                    />
                  ) : effectiveRoute === 'servers' ? (
                    <ServersPage
                      currentUser={boot.user}
                      networkEndpoints={networkEndpoints}
                      onHostUpdate={handleHostUpdate}
                      onServersUpdate={setServers}
                      onOpenServer={(id) => setSelectedServerId(id)}
                    />
                  ) : effectiveRoute === 'system' ? (
                    <SystemPage
                      currentUser={boot.user}
                      timezone={networkEndpoints?.timezone || DEFAULT_TIMEZONE}
                      onHostUpdate={handleHostUpdate}
                    />
                  ) : effectiveRoute === 'users' ? (
                    <UsersPage currentUser={boot.user} />
                  ) : (
                    <SettingsPage
                      user={boot.user}
                      currentTimezone={networkEndpoints?.timezone || DEFAULT_TIMEZONE}
                      onUserUpdated={(next) => setBoot({ kind: 'ready', user: next })}
                      onEndpointsUpdated={setNetworkEndpoints}
                    />
                  )}
                </motion.div>
              </AnimatePresence>
            </AppShell>
          );
        })()
      )}
    </MotionConfig>
  );
}

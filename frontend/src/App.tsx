import { useCallback, useEffect, useState } from 'react';
import { AnimatePresence, MotionConfig, motion } from 'motion/react';
import { AppShell, type NavRoute } from './components/AppShell';
import { ErrorState, LoadingSkeleton } from './components/ui/StateViews';
import {
  api,
  ApiError,
  hasGlobalPerm,
  type HostTelemetry,
  type ServerSummary,
  type UserProfile,
} from './lib/api';
import { LoginPage } from './pages/LoginPage';
import { ServerDetailPage } from './pages/ServerDetailPage';
import { ServersPage } from './pages/ServersPage';
import { SettingsPage } from './pages/SettingsPage';
import { SystemPage } from './pages/SystemPage';
import { UsersPage } from './pages/UsersPage';

type BootState =
  | { kind: 'loading' }
  | { kind: 'error'; message: string }
  | { kind: 'login'; initialized: boolean; version: string }
  | { kind: 'ready'; user: UserProfile };

export function App() {
  const [boot, setBoot] = useState<BootState>({ kind: 'loading' });
  const [route, setRoute] = useState<NavRoute>('servers');
  const [selectedServerId, setSelectedServerId] = useState<string | null>(null);
  const [selectedServerName, setSelectedServerName] = useState<string | null>(null);
  const [servers, setServers] = useState<ServerSummary[]>([]);
  const [dockerInfo, setDockerInfo] = useState<HostTelemetry['docker'] | null>(null);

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
        setBoot({ kind: 'ready', user });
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
      setSelectedServerId(null);
      setSelectedServerName(null);
      setBoot({ kind: 'login', initialized: true, version: '0.1.0' });
      setRoute('servers');
    }
  }, []);

  return (
    <MotionConfig reducedMotion="user">
      {boot.kind === 'loading' ? (
        <main className="mx-auto flex min-h-dvh max-w-[520px] items-center px-4">
          <div className="w-full">
            <LoadingSkeleton label="Connecting to ObsidianDeck control plane..." rows={3} />
          </div>
        </main>
      ) : boot.kind === 'error' ? (
        <main className="mx-auto flex min-h-dvh max-w-[520px] items-center px-4">
          <div className="w-full">
            <ErrorState
              title="Control plane unreachable"
              message={boot.message}
              onRetry={() => void bootstrap()}
            />
          </div>
        </main>
      ) : boot.kind === 'login' ? (
        <LoginPage
          initialized={boot.initialized}
          version={boot.version}
          onSuccess={(user) => setBoot({ kind: 'ready', user })}
        />
      ) : (
        (() => {
          const effectiveRoute =
            route === 'users' && !hasGlobalPerm(boot.user, 'users.manage') ? 'servers' : route;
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
              onLogout={handleLogout}
              dockerInfo={dockerInfo}
            >
              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={viewKey}
                  className="min-w-0"
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.18, ease: [0.16, 1, 0.3, 1] }}
                >
                  {effectiveRoute === 'servers' && selectedServerId ? (
                    <ServerDetailPage
                      serverId={selectedServerId}
                      currentUser={boot.user}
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
                      onHostUpdate={handleHostUpdate}
                      onServersUpdate={setServers}
                      onOpenServer={(id) => setSelectedServerId(id)}
                    />
                  ) : effectiveRoute === 'system' ? (
                    <SystemPage currentUser={boot.user} onHostUpdate={handleHostUpdate} />
                  ) : effectiveRoute === 'users' ? (
                    <UsersPage currentUser={boot.user} />
                  ) : (
                    <SettingsPage
                      user={boot.user}
                      onUserUpdated={(next) => setBoot({ kind: 'ready', user: next })}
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

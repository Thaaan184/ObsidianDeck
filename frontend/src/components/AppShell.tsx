import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  Activity,
  ChevronLeft,
  ChevronRight,
  Clock,
  Command,
  LogOut,
  Menu,
  Moon,
  Server,
  Settings,
  Sun,
  Users,
  X,
} from 'lucide-react';
import { motion } from 'motion/react';
import { BrandMark } from './BrandMark';
import { Dialog } from './ui/Dialog';
import { StatusBadge } from './ui/StatusBadge';
import { hasGlobalPerm, type DockerHealthInfo, type ServerSummary, type UserProfile } from '../lib/api';
import {
  getResolvedTheme,
  getThemePreference,
  subscribeThemeSync,
  toggleThemeQuick,
  type ThemePreference,
} from '../lib/theme';

export type NavRoute = 'servers' | 'system' | 'users' | 'settings';

interface NavGroup {
  label: string;
  items: { id: NavRoute; label: string; icon: typeof Server }[];
}

interface AppShellProps {
  user: UserProfile;
  route: NavRoute;
  breadcrumbDetail?: string | null;
  servers?: ServerSummary[];
  onSelectServer?: (serverId: string) => void;
  onNavigate: (next: NavRoute) => void;
  onLogout: () => Promise<void>;
  dockerInfo?: DockerHealthInfo | null;
  idleWarningSeconds?: number | null;
  onExtendSession?: () => void;
  children: ReactNode;
}

export function AppShell({
  user,
  route,
  breadcrumbDetail,
  servers = [],
  onSelectServer,
  onNavigate,
  onLogout,
  dockerInfo,
  idleWarningSeconds,
  onExtendSession,
  children,
}: AppShellProps) {
  const [collapsed, setCollapsed] = useState(false);
  const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [paletteQuery, setPaletteQuery] = useState('');
  const [themePref, setThemePref] = useState<ThemePreference>(() => getThemePreference());
  const mobileMenuTriggerRef = useRef<HTMLButtonElement>(null);

  useEffect(() => subscribeThemeSync(setThemePref), []);

  useEffect(() => {
    window.scrollTo(0, 0);
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setPaletteOpen((prev) => !prev);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  useEffect(() => {
    if (!mobileMenuOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setMobileMenuOpen(false);
        mobileMenuTriggerRef.current?.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [mobileMenuOpen]);

  const navGroups = useMemo<NavGroup[]>(() => {
    const opsItems: NavGroup['items'] = [{ id: 'servers', label: 'Servers', icon: Server }];
    if (user.role === 'owner') {
      opsItems.push({ id: 'system', label: 'System', icon: Activity });
    }
    const groups: NavGroup[] = [
      {
        label: 'Operations',
        items: opsItems,
      },
    ];
    if (hasGlobalPerm(user, 'users.manage')) {
      groups.push({
        label: 'Administration',
        items: [{ id: 'users', label: 'Users & Access', icon: Users }],
      });
    }
    groups.push({
      label: 'Account',
      items: [{ id: 'settings', label: 'Settings', icon: Settings }],
    });
    return groups;
  }, [user]);

  const allNavItems = useMemo(() => navGroups.flatMap((g) => g.items), [navGroups]);
  const activeItem = allNavItems.find((i) => i.id === route) ?? allNavItems[0];
  const isDark = getResolvedTheme(themePref) === 'dark';

  const paletteActions = useMemo(() => {
    const base = allNavItems.map((item) => ({
      id: `nav-${item.id}`,
      label: `Go to ${item.label}`,
      hint: 'Navigation',
      run: () => {
        onNavigate(item.id);
        setPaletteOpen(false);
      },
    }));
    for (const srv of servers) {
      if (onSelectServer) {
        base.push({
          id: `srv-${srv.id}`,
          label: `Open ${srv.name}`,
          hint: `${srv.software} ${srv.mc_version}`,
          run: () => {
            onSelectServer(srv.id);
            setPaletteOpen(false);
          },
        });
      }
    }
    base.push({
      id: 'toggle-theme',
      label: isDark ? 'Switch to Light theme' : 'Switch to Dark theme',
      hint: 'Appearance',
      run: () => {
        setThemePref(toggleThemeQuick());
        setPaletteOpen(false);
      },
    });
    base.push({
      id: 'logout',
      label: 'Sign out of ObsidianDeck',
      hint: 'Session',
      run: () => {
        setPaletteOpen(false);
        void onLogout();
      },
    });
    const q = paletteQuery.trim().toLowerCase();
    return q
      ? base.filter((a) => a.label.toLowerCase().includes(q) || a.hint.toLowerCase().includes(q))
      : base;
  }, [allNavItems, isDark, onLogout, onNavigate, onSelectServer, paletteQuery, servers]);

  const renderNavContent = (isMobileDrawer: boolean) => (
    <div className="flex h-full flex-col">
      <div className="flex h-14 items-center justify-between px-3.5 shadow-[inset_0_-1px_0_0_var(--ring-subtle)]">
        <a
          href="#servers"
          onClick={(e) => {
            e.preventDefault();
            onNavigate('servers');
            if (isMobileDrawer) setMobileMenuOpen(false);
          }}
          className="inline-flex items-center rounded-[8px] py-1 focus-visible:outline-offset-4"
        >
          <BrandMark compact={!isMobileDrawer && collapsed} />
        </a>
        {isMobileDrawer ? (
          <button
            type="button"
            onClick={() => {
              setMobileMenuOpen(false);
              mobileMenuTriggerRef.current?.focus();
            }}
            aria-label="Close navigation menu"
            className="inline-flex min-h-[44px] min-w-[44px] items-center justify-center rounded-[8px] text-[var(--text-muted)] hover:bg-[var(--tabs-bar-bg)] hover:text-[var(--text-primary)]"
          >
            <X size={18} aria-hidden="true" />
          </button>
        ) : (
          <button
            type="button"
            aria-expanded={!collapsed}
            aria-label={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
            onClick={() => setCollapsed((c) => !c)}
            className="hidden lg:inline-flex h-8 w-8 items-center justify-center rounded-[8px] text-[var(--text-muted)] hover:bg-[var(--tabs-bar-bg)] hover:text-[var(--text-primary)]"
          >
            {collapsed ? (
              <ChevronRight size={16} aria-hidden="true" />
            ) : (
              <ChevronLeft size={16} aria-hidden="true" />
            )}
          </button>
        )}
      </div>

      <nav aria-label="Primary navigation" className="min-h-0 flex-1 space-y-5 overflow-y-auto overscroll-contain px-2.5 py-4">
        {navGroups.map((group) => (
          <div key={group.label}>
            {(!collapsed || isMobileDrawer) && (
              <p className="text-micro-label px-2.5 pb-1.5">{group.label}</p>
            )}
            <ul className="space-y-1">
              {group.items.map((item) => {
                const Icon = item.icon;
                const active = route === item.id;
                return (
                  <li key={item.id}>
                    <a
                      href={`#${item.id}`}
                      aria-current={active ? 'page' : undefined}
                      aria-label={collapsed && !isMobileDrawer ? item.label : undefined}
                      onClick={(e) => {
                        e.preventDefault();
                        onNavigate(item.id);
                        if (isMobileDrawer) setMobileMenuOpen(false);
                      }}
                      className={`group relative flex min-h-[44px] sm:min-h-[38px] items-center gap-2.5 rounded-[8px] px-2.5 text-[13.5px] transition-colors duration-150 ${
                        active
                          ? 'font-semibold text-[var(--text-primary)]'
                          : 'font-[480] text-[var(--text-muted)] hover:bg-[var(--tabs-bar-bg)] hover:text-[var(--text-primary)]'
                      } ${collapsed && !isMobileDrawer ? 'justify-center px-0' : ''}`}
                    >
                      {active && (
                        <motion.span
                          layoutId={isMobileDrawer ? 'mobile-sidebar-pill' : 'desktop-sidebar-pill'}
                          transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }}
                          className="absolute inset-0 rounded-[8px] bg-[var(--tabs-pill-bg)] shadow-[var(--tabs-pill-shadow)]"
                        />
                      )}
                      {active && (
                        <span
                          aria-hidden="true"
                          className="relative z-10 h-4 w-[3px] rounded-full bg-[var(--accent)]"
                        />
                      )}
                      <Icon
                        size={17}
                        aria-hidden="true"
                        className={`relative z-10 ${active ? 'text-[var(--accent-text)]' : ''}`}
                      />
                      {(!collapsed || isMobileDrawer) && (
                        <span className="relative z-10 truncate">{item.label}</span>
                      )}
                    </a>
                  </li>
                );
              })}
            </ul>
          </div>
        ))}
      </nav>

      <div className="p-2.5 shadow-[inset_0_1px_0_0_var(--ring-subtle)]">
        <div
          className={`flex items-center gap-2.5 rounded-[8px] px-2.5 py-2 ${
            collapsed && !isMobileDrawer ? 'justify-center px-0' : ''
          }`}
        >
          <span
            aria-hidden="true"
            className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] bg-[var(--accent-tint)] font-mono-tabular text-[12px] font-bold text-[var(--accent-text)]"
          >
            {user.username.slice(0, 2).toUpperCase()}
          </span>
          {(!collapsed || isMobileDrawer) && (
            <div className="min-w-0 flex-1">
              <p className="truncate text-[13px] font-semibold text-[var(--text-primary)]">
                {user.username}
              </p>
              <p className="truncate text-[11px] text-[var(--text-muted)]">
                {user.role === 'owner'
                  ? 'Owner'
                  : user.role === 'sub_admin'
                    ? 'Sub-Admin'
                    : 'Sub-User'}
              </p>
            </div>
          )}
          {(!collapsed || isMobileDrawer) && (
            <button
              type="button"
              onClick={() => void onLogout()}
              aria-label="Sign out"
              className="inline-flex min-h-[44px] min-w-[44px] sm:min-h-[32px] sm:min-w-[32px] items-center justify-center rounded-[7px] text-[var(--text-muted)] hover:bg-[var(--tabs-bar-bg)] hover:text-[var(--danger-text)]"
            >
              <LogOut size={16} aria-hidden="true" />
            </button>
          )}
        </div>
      </div>
    </div>
  );

  return (
    <div className="fixed inset-0 flex h-dvh w-full overflow-clip bg-[var(--bg-canvas)] text-[var(--text-primary)]">
      <aside
        className={`hidden lg:flex lg:h-full lg:min-h-0 lg:shrink-0 lg:flex-col overflow-clip bg-[var(--bg-sidebar)] shadow-[inset_-1px_0_0_0_var(--ring-subtle)] transition-[width] duration-200 ease-[var(--ease-out-expo)] ${
          collapsed ? 'w-[68px]' : 'w-[244px]'
        }`}
      >
        {renderNavContent(false)}
      </aside>

      {mobileMenuOpen && (
        <div className="fixed inset-0 z-40 flex lg:hidden">
          <button
            type="button"
            aria-label="Close navigation backdrop"
            onClick={() => {
              setMobileMenuOpen(false);
              mobileMenuTriggerRef.current?.focus();
            }}
            className="fixed inset-0 bg-black/65"
          />
          <aside className="relative z-50 flex h-full min-h-0 w-[272px] max-w-[82vw] flex-col overflow-clip bg-[var(--bg-sidebar)] shadow-[inset_-1px_0_0_0_var(--ring-hover)]">
            {renderNavContent(true)}
          </aside>
        </div>
      )}

      <div className="flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-clip">
        <header className="command-bar shrink-0 z-30 flex h-14 items-center justify-between gap-3 px-4 sm:px-6">
          <div className="flex min-w-0 items-center gap-2.5">
            <button
              ref={mobileMenuTriggerRef}
              type="button"
              onClick={() => setMobileMenuOpen(true)}
              aria-expanded={mobileMenuOpen}
              aria-label="Open navigation menu"
              className="inline-flex min-h-[44px] items-center gap-1.5 rounded-[8px] px-2.5 text-[13px] font-medium text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] lg:hidden"
            >
              <Menu size={16} aria-hidden="true" />
              <span>Menu</span>
            </button>
            <div className="flex min-w-0 items-center gap-2 text-[14px]">
              <span className="truncate font-semibold text-[var(--text-primary)]">
                {activeItem.label}
              </span>
              {breadcrumbDetail && (
                <>
                  <span aria-hidden="true" className="text-[var(--text-muted)]">
                    /
                  </span>
                  <span className="truncate font-medium text-[var(--text-muted)]">
                    {breadcrumbDetail}
                  </span>
                </>
              )}
            </div>
          </div>

          <div className="flex items-center gap-2">
            {user.role === 'owner' && dockerInfo && (
              <div className="hidden sm:block">
                <StatusBadge
                  tone={dockerInfo.connected ? 'ok' : 'danger'}
                  label={
                    dockerInfo.connected
                      ? dockerInfo.mode === 'mock'
                        ? 'Mock Runtime'
                        : `Docker ${dockerInfo.version ?? 'Ready'}`
                      : 'Docker Offline'
                  }
                />
              </div>
            )}

            <button
              type="button"
              onClick={() => {
                setPaletteQuery('');
                setPaletteOpen(true);
              }}
              aria-label="Open command palette"
              className="inline-flex min-h-[44px] sm:min-h-[34px] items-center gap-2 rounded-[8px] bg-[var(--bg-elevated)] px-2.5 text-[12px] font-[550] text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] transition-[color,box-shadow] duration-150 hover:text-[var(--text-primary)] hover:shadow-[inset_0_0_0_1px_var(--ring-hover)]"
            >
              <Command size={14} aria-hidden="true" />
              <span className="hidden md:inline">Quick jump</span>
              <kbd className="hidden md:inline rounded bg-[var(--bg-surface)] px-1.5 py-0.5 text-[11px] text-[var(--text-muted)]">
                Ctrl+K
              </kbd>
            </button>

            <button
              type="button"
              onClick={() => setThemePref(toggleThemeQuick())}
              aria-label={isDark ? 'Switch to light theme' : 'Switch to dark theme'}
              className="inline-flex min-h-[44px] min-w-[44px] sm:min-h-[34px] sm:min-w-[34px] items-center justify-center rounded-[8px] bg-[var(--bg-elevated)] text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] transition-[color,box-shadow] duration-150 hover:text-[var(--text-primary)] hover:shadow-[inset_0_0_0_1px_var(--ring-hover)]"
            >
              {isDark ? <Sun size={16} aria-hidden="true" /> : <Moon size={16} aria-hidden="true" />}
            </button>
          </div>
        </header>

        <div
          data-testid="workspace-scroll"
          className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain [overflow-anchor:none] [scrollbar-gutter:stable]"
        >
          <main className="mx-auto w-full min-w-0 max-w-[1280px] px-4 py-6 sm:px-6 lg:py-8">
            {typeof idleWarningSeconds === 'number' && idleWarningSeconds > 0 && (
              <div
                role="status"
                className="mb-5 flex flex-wrap items-center justify-between gap-3 rounded-[10px] bg-[var(--warn-tint)] px-4 py-2.5 text-[13px] text-[var(--warn-text)] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
              >
                <span className="inline-flex items-center gap-2 font-medium">
                  <Clock size={15} aria-hidden="true" />
                  <span>Session will lock automatically in {idleWarningSeconds}s due to inactivity.</span>
                </span>
                {onExtendSession && (
                  <button
                    type="button"
                    onClick={onExtendSession}
                    className="rounded-[7px] bg-[var(--bg-surface)] px-3 py-1 text-[12px] font-semibold text-[var(--text-primary)] shadow-[inset_0_0_0_1px_var(--ring-hover)] hover:bg-[var(--bg-elevated)]"
                  >
                    Stay signed in
                  </button>
                )}
              </div>
            )}
            {children}
          </main>
        </div>
      </div>

      <Dialog
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        title="Quick jump"
        description="Jump to a page, open a Minecraft instance, or switch color scheme."
        palette
      >
        <div className="space-y-3">
          <label htmlFor="cmd-palette-search" className="sr-only">
            Filter commands
          </label>
          <input
            id="cmd-palette-search"
            autoFocus
            type="search"
            placeholder="Type a destination, server, or action..."
            value={paletteQuery}
            onChange={(e) => setPaletteQuery(e.target.value)}
            className="w-full min-h-[44px] sm:min-h-[38px] rounded-[8px] bg-[var(--bg-elevated)] px-3 text-[14px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] shadow-[inset_0_0_0_1px_var(--ring-subtle)] focus:shadow-[inset_0_0_0_1.5px_var(--accent)] focus:outline-none"
          />
          <ul className="max-h-[260px] space-y-1 overflow-y-auto overscroll-contain">
            {paletteActions.length === 0 ? (
              <li className="px-3 py-4 text-center text-[13px] text-[var(--text-muted)]">
                No matching command found.
              </li>
            ) : (
              paletteActions.map((act) => (
                <li key={act.id}>
                  <button
                    type="button"
                    onClick={act.run}
                    className="flex min-h-[44px] sm:min-h-[38px] w-full items-center justify-between rounded-[8px] px-3 text-left text-[13px] font-[550] text-[var(--text-primary)] hover:bg-[var(--tabs-bar-bg)]"
                  >
                    <span>{act.label}</span>
                    <span className="text-[11px] text-[var(--text-muted)]">{act.hint}</span>
                  </button>
                </li>
              ))
            )}
          </ul>
        </div>
      </Dialog>
    </div>
  );
}

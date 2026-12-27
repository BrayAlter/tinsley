import { Icon } from './Icons';
import { EnvironmentBadge, RolePill } from './ui';
import { navItem } from './nav';
import { cx, initials } from '../format';
import { isAdminRole, useSession } from '../session';
import type { Route } from '../router';

const IS_MAC = typeof navigator !== 'undefined' && /Mac|iPhone|iPad|iPod/i.test(navigator.platform || '');

export function Topbar({
  route,
  collapsed,
  onToggleCollapse,
  sidebarOpen,
  onOpenMenu,
  onOpenPalette,
}: {
  route: Route;
  collapsed: boolean;
  onToggleCollapse: () => void;
  sidebarOpen: boolean;
  onOpenMenu: () => void;
  onOpenPalette: () => void;
}) {
  const { user, environment, logout, logoutPending, openDevMode } = useSession();
  const admin = isAdminRole(user.role);
  const devOn = user.developer_mode;
  const current = navItem(route.page);

  return (
    <header className="topbar">
      <div className="topbar-left">
        <button
          type="button"
          className="icon-btn topbar-menu"
          onClick={onOpenMenu}
          aria-label={sidebarOpen ? 'Close navigation' : 'Open navigation'}
          aria-controls="app-sidebar"
          aria-expanded={sidebarOpen}
        >
          <Icon name={sidebarOpen ? 'close' : 'menu'} size={19} />
        </button>
        <button
          type="button"
          className="icon-btn topbar-collapse"
          onClick={onToggleCollapse}
          aria-label={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
          title={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
          aria-pressed={collapsed}
        >
          <Icon name={collapsed ? 'chevronRight' : 'chevronLeft'} size={18} />
        </button>
        <span className="topbar-crumb" aria-label={`Current module: ${current.label}`}>
          <span>Workshop</span>
          <span className="topbar-crumb-sep" aria-hidden="true" />
          <strong>{current.label}</strong>
        </span>
        <button type="button" className="search-trigger" onClick={onOpenPalette} aria-label="Open global search and command palette">
          <Icon name="search" size={16} />
          <span className="search-trigger-text">Search players, items, pages…</span>
          <kbd className="kbd">{IS_MAC ? '⌘ K' : 'Ctrl K'}</kbd>
        </button>
      </div>

      <div className="topbar-right">
        <EnvironmentBadge environment={environment} className="topbar-env" showScope />

        {admin ? (
          <button
            type="button"
            className={cx('dev-chip', devOn && 'is-on')}
            onClick={() => openDevMode(!devOn)}
            aria-pressed={devOn}
            aria-label={`Developer Mode is ${devOn ? 'on' : 'off'}. ${devOn ? 'Click to lock it again' : 'Click to enable it'} (password required).`}
            title={
              devOn
                ? 'Developer Mode: On — elevated actions are unlocked for this session. Click to lock it again (password required).'
                : 'Developer Mode: Off — elevated actions are locked. Click to enable them for this session (password required).'
            }
          >
            <Icon name={devOn ? 'key' : 'shield'} size={14} />
            <span className="dev-chip-dot" aria-hidden="true" />
            <span className="dev-chip-label">Developer Mode</span>
            <span className="dev-chip-state">{devOn ? 'On' : 'Off'}</span>
          </button>
        ) : (
          <span className="dev-chip is-locked" title="Developer Mode: Locked — requires an owner or admin role.">
            <Icon name="lock" size={13} />
            <span className="dev-chip-label">Developer Mode</span>
            <span className="dev-chip-state">Locked</span>
          </span>
        )}

        <div className="topbar-divider" aria-hidden="true" />

        <div className="topbar-user" title={`Signed in as ${user.username}`}>
          <span className="avatar" aria-hidden="true">
            {initials(user.username)}
          </span>
          <span className="topbar-user-text">
            <span className="topbar-username">{user.username}</span>
            <RolePill role={user.role} />
          </span>
        </div>

        <button type="button" className="btn btn-sm btn-ghost topbar-logout" onClick={logout} disabled={logoutPending} title="Sign out" aria-label="Sign out">
          <Icon name="logout" size={16} />
          <span className="topbar-logout-text">{logoutPending ? 'Signing out…' : 'Sign out'}</span>
        </button>
      </div>
    </header>
  );
}

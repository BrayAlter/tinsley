import { BrandEmblem, BrandLogo } from './Brand';
import { Icon } from './Icons';
import { NAV_GROUPS } from './nav';
import { cx } from '../format';
import { routeHref } from '../router';
import type { Route } from '../router';
import { useDatabaseMode } from '../session';

export function Sidebar({
  route,
  collapsed,
  mobileOpen,
  onNavigate,
}: {
  route: Route;
  collapsed: boolean;
  mobileOpen: boolean;
  onNavigate: () => void;
}) {
  const dbMode = useDatabaseMode();
  return (
    <aside id="app-sidebar" className={cx('sidebar', collapsed && 'is-collapsed', mobileOpen && 'is-open')} aria-label="Sidebar">
      <a className="brand" href={routeHref('overview')} onClick={onNavigate} aria-label="BLUEPRINT — Tinsley Administration Suite, go to Overview">
        <BrandLogo size={36} />
      </a>

      <nav className="nav" aria-label="Modules">
        {NAV_GROUPS.map((group) => (
          <div className="nav-group" key={group.label}>
            <div className="nav-group-label">
              <span>{group.label}</span>
            </div>
            <ul className="nav-list">
              {group.items.map((item) => {
                const active = route.page === item.id;
                return (
                  <li key={item.id}>
                    <a
                      href={routeHref(item.id)}
                      className={cx('nav-item', active && 'is-active')}
                      aria-current={active ? 'page' : undefined}
                      title={`${item.label} — ${item.description}`}
                      onClick={onNavigate}
                    >
                      <span className="nav-icon">
                        <Icon name={item.icon} size={17} />
                      </span>
                      <span className="nav-label">{item.label}</span>
                      {active ? <span className="nav-active-mark" aria-hidden="true" /> : null}
                    </a>
                  </li>
                );
              })}
            </ul>
          </div>
        ))}
      </nav>

      <div className="sidebar-foot">
        <div className="sidebar-foot-tag">Engineer your own world.</div>
        <div className="sidebar-foot-meta">
          <span>Phase III</span>
          <span className="dot-sep" aria-hidden="true">·</span>
          <span>{dbMode ? 'Database mode' : 'Local control plane'}</span>
        </div>
      </div>
    </aside>
  );
}

/** Kept as a compatibility alias for callers that only need the mark. */
export function BrandMark({ size = 40 }: { size?: number }) {
  return <BrandEmblem size={size} title="BLUEPRINT emblem" />;
}

import { NAV_GROUPS } from './nav';
import { Icon } from './Icons';
import { cx } from '../format';
import { routeHref } from '../router';
import type { Route } from '../router';

export function BrandMark({ size = 36 }: { size?: number }) {
  return (
    <svg className="brand-mark" viewBox="0 0 48 48" width={size} height={size} aria-hidden="true" focusable="false">
      <rect x="1" y="1" width="46" height="46" rx="11" className="brand-mark-bg" />
      <rect x="4.5" y="4.5" width="39" height="39" rx="8" className="brand-mark-frame" />
      <path d="M10 36h28M10 14h28M16 14v22M32 14v22" className="brand-mark-grid" />
      <path d="M19 34V14h7.4a4.8 4.8 0 0 1 0 9.6H19 M19 23.6h8.2a5.2 5.2 0 0 1 0 10.4H19" className="brand-mark-letter" />
    </svg>
  );
}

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
  return (
    <aside id="app-sidebar" className={cx('sidebar', collapsed && 'is-collapsed', mobileOpen && 'is-open')} aria-label="Sidebar">
      <a className="brand" href={routeHref('overview')} onClick={onNavigate} aria-label="BLUEPRINT — Tinsley Administration Suite, go to Overview">
        <BrandMark />
        <span className="brand-text">
          <span className="brand-name">BLUEPRINT</span>
          <span className="brand-sub">Tinsley Administration Suite</span>
        </span>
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
          <span>Phase II</span>
          <span className="dot-sep" aria-hidden="true">
            ·
          </span>
          <span>Control plane</span>
        </div>
      </div>
    </aside>
  );
}

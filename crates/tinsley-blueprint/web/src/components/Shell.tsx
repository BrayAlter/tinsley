import { useCallback, useEffect, useState } from 'react';
import { useRoute } from '../hooks';
import { cx } from '../format';
import { CommandPalette } from './CommandPalette';
import { ErrorBoundary } from './ErrorBoundary';
import { Sidebar } from './Sidebar';
import { Topbar } from './Topbar';
import { PageRouter } from '../pages/routes';

const COLLAPSE_KEY = 'bp.sidebar.collapsed';

function readCollapsed(): boolean {
  try {
    return window.localStorage.getItem(COLLAPSE_KEY) === '1';
  } catch {
    return false;
  }
}

export function Shell() {
  const route = useRoute();
  const [collapsed, setCollapsed] = useState<boolean>(readCollapsed);
  const [mobileOpen, setMobileOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);

  const toggleCollapse = useCallback(() => {
    setCollapsed((c) => {
      const next = !c;
      try {
        window.localStorage.setItem(COLLAPSE_KEY, next ? '1' : '0');
      } catch {
        /* storage unavailable — keep in-memory */
      }
      return next;
    });
  }, []);

  // Close the mobile drawer whenever the route changes and scroll to top on page change.
  const routeKey = `${route.page}/${route.path.join('/')}`;
  useEffect(() => {
    setMobileOpen(false);
    window.scrollTo({ top: 0 });
  }, [routeKey]);

  // Lock page scrolling behind the open mobile navigation drawer.
  useEffect(() => {
    if (!mobileOpen) return;
    const previous = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      document.body.style.overflow = previous;
    };
  }, [mobileOpen]);

  // Close the mobile drawer on Escape.
  useEffect(() => {
    if (!mobileOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMobileOpen(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [mobileOpen]);

  // Global command palette shortcut: Ctrl/Cmd + K.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setPaletteOpen((open) => !open);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  return (
    <div className={cx('app-shell', collapsed && 'is-collapsed')}>
      <a className="skip-link" href="#main-content">
        Skip to content
      </a>
      <Sidebar route={route} collapsed={collapsed} mobileOpen={mobileOpen} onNavigate={() => setMobileOpen(false)} />
      {mobileOpen ? <div className="sidebar-scrim" onClick={() => setMobileOpen(false)} aria-hidden="true" /> : null}
      <div className="main">
        <Topbar
          route={route}
          collapsed={collapsed}
          onToggleCollapse={toggleCollapse}
          sidebarOpen={mobileOpen}
          onOpenMenu={() => setMobileOpen((o) => !o)}
          onOpenPalette={() => setPaletteOpen(true)}
        />
        <main className="page" id="main-content" tabIndex={-1}>
          <ErrorBoundary resetKey={routeKey}>
            <PageRouter route={route} />
          </ErrorBoundary>
        </main>
      </div>
      <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} />
    </div>
  );
}

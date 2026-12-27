import { useEffect, useId, useMemo, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';
import { api, toApiError } from '../api';
import { useDebounced } from '../hooks';
import { rememberItems } from '../names';
import { normalizeCatalogPage, normalizePlayerList } from '../normalize';
import { navigate } from '../router';
import { isAdminRole, useSession } from '../session';
import type { CatalogItem, CatalogPage, PlayerListResponse, PlayerSummary } from '../types';
import { cx, text } from '../format';
import { Icon } from './Icons';
import type { IconName } from './Icons';
import { useBodyScrollLock, useFocusTrap } from './Modal';
import { NAV_ITEMS } from './nav';

interface PaletteItem {
  key: string;
  section: string;
  label: string;
  sub?: string;
  icon: IconName;
  run: () => void;
}

export function CommandPalette({ open, onClose }: { open: boolean; onClose: () => void }) {
  if (!open) return null;
  return <PaletteInner onClose={onClose} />;
}

function PaletteInner({ onClose }: { onClose: () => void }) {
  const { user, openDevMode } = useSession();
  const [query, setQuery] = useState('');
  const debounced = useDebounced(query.trim(), 180);
  const [players, setPlayers] = useState<PlayerSummary[] | null>(null);
  const [items, setItems] = useState<CatalogItem[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [active, setActive] = useState(0);
  const panelRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const listId = useId();
  const seq = useRef(0);

  useFocusTrap(panelRef, onClose);
  useBodyScrollLock(true);

  // Dynamic entity search (players + catalog) once the operator types something.
  useEffect(() => {
    const q = debounced;
    const mySeq = ++seq.current;
    if (!q) {
      setPlayers(null);
      setItems(null);
      setSearching(false);
      setSearchError(null);
      return;
    }
    let cancelled = false;
    setSearching(true);
    setSearchError(null);
    Promise.allSettled([
      api<PlayerListResponse>(`/api/players?q=${encodeURIComponent(q)}&limit=6&offset=0`).then(normalizePlayerList),
      api<CatalogPage>(`/api/catalog?q=${encodeURIComponent(q)}&limit=6&sort=name`).then(normalizeCatalogPage),
    ]).then(([pRes, cRes]) => {
      if (cancelled || mySeq !== seq.current) return;
      let err: string | null = null;
      if (pRes.status === 'fulfilled') setPlayers(pRes.value.players);
      else {
        setPlayers([]);
        err = toApiError(pRes.reason).message;
      }
      if (cRes.status === 'fulfilled') {
        rememberItems(cRes.value.items);
        setItems(cRes.value.items);
      } else {
        setItems([]);
        err = err ?? toApiError(cRes.reason).message;
      }
      setSearchError(err);
      setSearching(false);
    });
    return () => {
      cancelled = true;
    };
  }, [debounced]);

  const q = query.trim().toLowerCase();

  const pageItems = useMemo<PaletteItem[]>(() => {
    return NAV_ITEMS.filter((n) => !q || n.label.toLowerCase().includes(q) || n.group.toLowerCase().includes(q) || n.keywords.includes(q)).map((n) => ({
      key: `page:${n.id}`,
      section: 'Pages',
      label: n.label,
      sub: `${n.group} · ${n.description}`,
      icon: n.icon,
      run: () => {
        onClose();
        navigate(n.id);
      },
    }));
  }, [q, onClose]);

  const actionItems = useMemo<PaletteItem[]>(() => {
    const list: PaletteItem[] = [];
    if (isAdminRole(user.role)) {
      const label = user.developer_mode ? 'Disable Developer Mode' : 'Enable Developer Mode';
      if (!q || label.toLowerCase().includes(q) || 'developer dev mode elevation'.includes(q)) {
        list.push({
          key: 'action:dev-mode',
          section: 'Actions',
          label,
          sub: 'Session elevation · password re-entry required',
          icon: 'key',
          run: () => {
            onClose();
            openDevMode(!user.developer_mode);
          },
        });
      }
    }
    const compose = 'Compose Sparrow Post mail';
    if (!q || compose.toLowerCase().includes(q) || 'mail send message'.includes(q)) {
      list.push({
        key: 'action:compose',
        section: 'Actions',
        label: compose,
        sub: 'World · Sparrow Post composer',
        icon: 'send',
        run: () => {
          onClose();
          navigate('sparrow');
        },
      });
    }
    return list;
  }, [q, onClose, openDevMode, user.developer_mode, user.role]);

  const playerItems = useMemo<PaletteItem[]>(() => {
    if (!q || !players) return [];
    return players.map((p) => ({
      key: `player:${p.account}`,
      section: 'Players',
      label: p.account,
      sub: `UID ${text(p.uid ?? '—')} · Level ${p.level ?? '—'} · World ${p.world_level ?? '—'} · ${p.online ? 'Online' : 'Offline'}`,
      icon: 'user',
      run: () => {
        onClose();
        navigate(`players/${encodeURIComponent(p.account)}`);
      },
    }));
  }, [players, q, onClose]);

  const catalogItems = useMemo<PaletteItem[]>(() => {
    if (!q || !items) return [];
    return items.map((it) => ({
      key: `item:${text(it.id)}`,
      section: 'Catalog',
      label: it.name || `Item #${text(it.id)}`,
      sub: `#${text(it.id)} · ${it.category} · Rarity ${it.rarity ?? '—'}`,
      icon: 'book',
      run: () => {
        onClose();
        navigate(`catalog/item/${encodeURIComponent(text(it.id))}`);
      },
    }));
  }, [items, q, onClose]);

  const flat = useMemo(() => [...pageItems, ...actionItems, ...playerItems, ...catalogItems], [pageItems, actionItems, playerItems, catalogItems]);
  const activeIndex = Math.min(active, Math.max(0, flat.length - 1));

  useEffect(() => {
    setActive(0);
  }, [q, players, items]);

  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>('[data-active="true"]');
    if (el) el.scrollIntoView({ block: 'nearest' });
  }, [activeIndex, flat.length]);

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActive((a) => Math.min(Math.max(0, flat.length - 1), a + 1));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActive((a) => Math.max(0, a - 1));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      flat[activeIndex]?.run();
    }
  };

  const sections: { label: string; items: PaletteItem[] }[] = [
    { label: 'Pages', items: pageItems },
    { label: 'Actions', items: actionItems },
    { label: 'Players', items: playerItems },
    { label: 'Catalog', items: catalogItems },
  ];
  let runningIndex = -1;

  return (
    <div
      className="palette-overlay"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div ref={panelRef} className="palette-panel" role="dialog" aria-modal="true" aria-label="Global search and command palette" tabIndex={-1}>
        <div className="palette-search">
          <Icon name="search" size={18} />
          <input
            className="palette-input"
            data-autofocus
            type="text"
            role="combobox"
            aria-expanded="true"
            aria-controls={listId}
            aria-activedescendant={flat.length > 0 ? `pal-opt-${activeIndex}` : undefined}
            aria-label="Search pages, players and catalog items"
            aria-autocomplete="list"
            autoComplete="off"
            spellCheck={false}
            placeholder="Search pages, players, catalog items…"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={onKeyDown}
          />
          <kbd className="kbd">Esc</kbd>
        </div>

        <div className="palette-results" id={listId} role="listbox" aria-label="Command results" ref={listRef}>
          {sections.map((section) => {
            if (section.items.length === 0) return null;
            return (
              <div className="palette-section" key={section.label}>
                <div className="palette-section-label eyebrow">
                  {section.label}
                  <span className="palette-section-count">{section.items.length}</span>
                </div>
                {section.items.map((item) => {
                  runningIndex += 1;
                  const idx = runningIndex;
                  return (
                    <button
                      key={item.key}
                      id={`pal-opt-${idx}`}
                      type="button"
                      role="option"
                      aria-selected={idx === activeIndex}
                      data-active={idx === activeIndex ? 'true' : undefined}
                      className={cx('palette-item', idx === activeIndex && 'is-active')}
                      onMouseEnter={() => setActive(idx)}
                      onClick={item.run}
                    >
                      <span className="palette-item-icon">
                        <Icon name={item.icon} size={16} />
                      </span>
                      <span className="palette-item-text">
                        <span className="palette-item-label">{item.label}</span>
                        {item.sub ? <span className="palette-item-sub">{item.sub}</span> : null}
                      </span>
                      <Icon name="arrowUpRight" size={14} className="palette-item-go" />
                    </button>
                  );
                })}
              </div>
            );
          })}

          {q && searching ? <div className="palette-status">Searching players and catalog…</div> : null}
          {q && !searching && searchError && flat.length === 0 ? <div className="palette-status palette-status-error">Search failed: {searchError}</div> : null}
          {q && !searching && !searchError && flat.length === 0 ? <div className="palette-status">No pages, players or catalog items match “{query.trim()}”.</div> : null}
          {!q ? <div className="palette-tip">Type to search players by account name and catalog items by name or ID.</div> : null}
        </div>

        <div className="palette-foot" aria-hidden="true">
          <span>
            <kbd className="kbd">↑</kbd>
            <kbd className="kbd">↓</kbd> navigate
          </span>
          <span>
            <kbd className="kbd">↵</kbd> open
          </span>
          <span>
            <kbd className="kbd">Esc</kbd> close
          </span>
        </div>
      </div>
    </div>
  );
}

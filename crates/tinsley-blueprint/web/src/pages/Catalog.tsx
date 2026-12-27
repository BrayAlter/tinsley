import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ApiError, api, toApiError } from '../api';
import { useAsync, useDebounced } from '../hooks';
import { normalizeCatalogItemDetail, normalizeCatalogMeta, normalizeCatalogPage, normalizeServices } from '../normalize';
import { deriveGateway, gatewayBlockReason } from '../dev';
import { rememberItems } from '../names';
import type { CatalogItem, CatalogItemDetail, CatalogMeta, CatalogPage, Id, ServiceStatus } from '../types';
import { navigate, routeHref } from '../router';
import type { Route } from '../router';
import { isAdminRole, isStaffRole, useCapability, useSession } from '../session';
import { cx, fmtDateTime, fmtNumber, text, titleCase } from '../format';
import { Icon } from '../components/Icons';
import type { IconName } from '../components/Icons';
import { ItemIcon, RarityPill, rarityLabel, rarityTone, safeIconUrl } from '../components/CatalogBits';
import { Modal } from '../components/Modal';
import { NumberField } from '../components/NumberField';
import { DataValue } from '../components/DataValue';
import { DevGrantDialog } from '../components/DevGrantDialog';
import type { GrantItem } from '../components/DevGrantDialog';
import {
  CapabilityNotice,
  Card,
  CopyButton,
  EmptyState,
  ErrorState,
  InlineAlert,
  Pagination,
  Segmented,
  Skeleton,
} from '../components/ui';

const PAGE_SIZE = 48;

interface SelectionEntry {
  item: CatalogItem;
  count: number;
}

interface CatalogGroup {
  key: string;
  name: string;
  items: CatalogItem[];
}

const CATEGORY_ICONS: Record<string, IconName> = {
  characters: 'user',
  motives: 'diamond',
  implements: 'package',
  epiphanies: 'eye',
  catalysts: 'activity',
  equipment: 'shield',
  materials: 'layers',
  consumables: 'plus',
  currencies: 'coins',
  quest_items: 'scroll',
  other: 'grid',
};

function categoryIcon(id: string): IconName {
  return CATEGORY_ICONS[id] ?? 'package';
}

/** Placeholder names ("Item #123", "Character 101") are never treated as variant groups. */
function isGroupableName(name: string): boolean {
  const n = name.trim();
  if (!n) return false;
  if (/^item\s+#?\s*\d+$/i.test(n)) return false;
  if (/^character\s+\d+$/i.test(n)) return false;
  return true;
}

function compareIds(a: Id, b: Id): number {
  const sa = text(a);
  const sb = text(b);
  if (/^\d+$/.test(sa) && /^\d+$/.test(sb)) return Number(sa) - Number(sb);
  return sa.localeCompare(sb);
}

function groupItems(items: CatalogItem[], group: boolean): CatalogGroup[] {
  if (!group) return items.map((it) => ({ key: text(it.id), name: it.name || `Item #${text(it.id)}`, items: [it] }));
  const map = new Map<string, CatalogItem[]>();
  for (const it of items) {
    const name = (it.name ?? '').trim();
    const key = isGroupableName(name) ? `n:${name}` : `id:${text(it.id)}`;
    const list = map.get(key);
    if (list) list.push(it);
    else map.set(key, [it]);
  }
  return Array.from(map.values()).map((list) => ({
    key: text(list[0].id),
    name: list[0].name || `Item #${text(list[0].id)}`,
    items: [...list].sort((a, b) => compareIds(a.id, b.id)),
  }));
}

export function CatalogPage({ route }: { route: Route }) {
  const { user } = useSession();
  const admin = isAdminRole(user.role);
  const staff = isStaffRole(user.role);
  const { blocked: catalogBlocked } = useCapability('catalog');
  const { feature: devFeature, blocked: devBlocked } = useCapability('developer_mode');

  const itemId = route.path[0] === 'item' ? (route.path[1] ?? '') : '';

  /* ----------------------------- filters ----------------------------- */
  const [query, setQuery] = useState('');
  const debouncedQuery = useDebounced(query.trim(), 320);
  const [category, setCategory] = useState('');
  const [rarity, setRarity] = useState('');
  const [sort, setSort] = useState<'name' | 'id' | 'rarity'>('name');
  const [view, setView] = useState<'grid' | 'list'>('grid');
  // Grouping is opt-in: by default every loaded item gets its own card so the grid is full.
  const [groupVariants, setGroupVariants] = useState(false);

  /* ----------------------------- listing ----------------------------- */
  const [items, setItems] = useState<CatalogItem[]>([]);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(true);
  const [refreshTick, setRefreshTick] = useState(0);
  const [offset, setOffset] = useState(0);
  const [error, setError] = useState<ApiError | null>(null);
  const [pageError, setPageError] = useState<ApiError | null>(null);
  const seqRef = useRef(0);

  const metaState = useAsync<CatalogMeta>((signal) => api<CatalogMeta>('/api/catalog/meta', { signal }).then(normalizeCatalogMeta), []);

  const servicesState = useAsync<ServiceStatus[]>(
    (signal) => (admin ? api<unknown>('/api/services', { signal }).then(normalizeServices) : Promise.resolve([])),
    [admin],
  );
  const gateway = useMemo(() => deriveGateway(servicesState.data), [servicesState.data]);
  const gatewayUnknown = servicesState.error !== null || (servicesState.data !== null && servicesState.data.length > 0 && !gateway.known);

  const buildQuery = useCallback(
    (offset: number) => {
      const params = new URLSearchParams();
      params.set('limit', String(PAGE_SIZE));
      params.set('offset', String(offset));
      if (debouncedQuery) params.set('q', debouncedQuery);
      if (category) params.set('category', category);
      if (rarity !== '') params.set('rarity', rarity);
      params.set('sort', sort);
      return `/api/catalog?${params.toString()}`;
    },
    // refreshTick/offset are deliberate dependencies: changing them re-runs the page load.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [debouncedQuery, category, rarity, sort, offset, refreshTick],
  );

  // A new filter or sort resets to the first page.
  useEffect(() => {
    setOffset(0);
  }, [debouncedQuery, category, rarity, sort]);

  useEffect(() => {
    const seq = ++seqRef.current;
    setLoading(true);
    setError(null);
    setPageError(null);
    api<CatalogPage>(buildQuery(offset))
      .then((raw) => {
        if (seq !== seqRef.current) return;
        const page = normalizeCatalogPage(raw);
        rememberItems(page.items);
        setItems(page.items);
        setTotal(page.total);
        setLoading(false);
        if (page.items.length === 0 && offset > 0 && page.total > 0) {
          setOffset(Math.max(0, Math.floor((page.total - 1) / PAGE_SIZE) * PAGE_SIZE));
        }
      })
      .catch((err: unknown) => {
        if (seq !== seqRef.current) return;
        setError(toApiError(err));
        setItems([]);
        setTotal(0);
        setLoading(false);
      });
  }, [buildQuery, offset]);

  /* ----------------------------- options ----------------------------- */
  const categoryOptions = useMemo(() => {
    const fromMeta = metaState.data?.categories ?? [];
    if (fromMeta.length > 0) return fromMeta;
    const seen = new Map<string, number>();
    for (const it of items) seen.set(it.category, (seen.get(it.category) ?? 0) + 1);
    return Array.from(seen.entries()).map(([id, count]) => ({ id, label: titleCase(id), count }));
  }, [metaState.data, items]);

  const categoryNav = useMemo(() => {
    const fromMeta = metaState.data?.categories ?? [];
    if (fromMeta.length > 0) {
      // Every category reported by the backend stays reachable, including zero-count ones,
      // so the rail reconciles with the catalog total.
      return fromMeta.map((c) => ({ id: c.id, label: c.label || titleCase(c.id), count: c.count }));
    }
    return categoryOptions;
  }, [metaState.data, categoryOptions]);

  const rarityOptions = useMemo(() => {
    const fromMeta = metaState.data?.rarities ?? [];
    if (fromMeta.length > 0) return [...fromMeta].sort((a, b) => a - b);
    const seen = new Set<number>();
    for (const it of items) if (it.rarity !== null) seen.add(it.rarity);
    return Array.from(seen).sort((a, b) => a - b);
  }, [metaState.data, items]);

  const filtersActive = Boolean(debouncedQuery || category || rarity !== '' || sort !== 'name');

  const clearFilters = () => {
    setQuery('');
    setCategory('');
    setRarity('');
    setSort('name');
  };

  /* ----------------------------- selection ---------------------------- */
  const [selected, setSelected] = useState<Map<string, SelectionEntry>>(new Map());
  const [grantItems, setGrantItems] = useState<GrantItem[] | null>(null);

  const toggleSelect = (item: CatalogItem) => {
    setSelected((prev) => {
      const next = new Map(prev);
      const key = text(item.id);
      if (next.has(key)) next.delete(key);
      else next.set(key, { item, count: 1 });
      return next;
    });
  };
  const setSelectedCount = (key: string, count: number) => {
    setSelected((prev) => {
      const cur = prev.get(key);
      if (!cur) return prev;
      const next = new Map(prev);
      next.set(key, { ...cur, count });
      return next;
    });
  };
  const removeSelected = (key: string) => {
    setSelected((prev) => {
      const next = new Map(prev);
      next.delete(key);
      return next;
    });
  };
  const toggleGroupSelect = (group: CatalogGroup) => {
    setSelected((prev) => {
      const next = new Map(prev);
      const allSelected = group.items.every((it) => next.has(text(it.id)));
      if (allSelected) {
        for (const it of group.items) next.delete(text(it.id));
      } else {
        for (const it of group.items) {
          const key = text(it.id);
          if (!next.has(key)) next.set(key, { item: it, count: 1 });
        }
      }
      return next;
    });
  };

  const selectionList = useMemo(() => Array.from(selected.entries()), [selected]);
  const selectionUnits = selectionList.reduce((sum, [, s]) => sum + (s.count || 0), 0);
  const selectedKeys = useMemo(() => new Set(selected.keys()), [selected]);

  const sendSelection = () => {
    const encoded = selectionList.map(([key, s]) => `${key}:${s.count}`).join(',');
    navigate(`sparrow?items=${encodeURIComponent(encoded)}`);
  };

  const grantBlockedReason = !admin
    ? 'Direct grants require an owner or admin role.'
    : devBlocked
      ? `${devFeature?.label ?? 'Developer Mode'}: ${devFeature?.note || 'unavailable in this build'}.`
      : !user.developer_mode
        ? 'Enable Developer Mode in the top bar to grant items directly.'
        : gateway.known && gateway.running
          ? gatewayBlockReason(gateway) || 'A gateway is running — stop both gateways in Services & Builds before direct grants.'
          : '';
  const canGrant = grantBlockedReason === '';

  const grantSelection = () => {
    setGrantItems(selectionList.map(([, s]) => ({ id: s.item.id, name: s.item.name, count: s.count, category: s.item.category, rarity: s.item.rarity, icon_url: s.item.icon_url })));
  };

  /* ----------------------------- groups ------------------------------- */
  const groups = useMemo(() => groupItems(items, groupVariants && view === 'grid'), [items, groupVariants, view]);
  const groupedVariants = useMemo(() => groups.reduce((sum, g) => sum + (g.items.length > 1 ? g.items.length - 1 : 0), 0), [groups]);

  /* ----------------------------- drawer ------------------------------- */
  const detailState = useAsync<CatalogItemDetail | null>(
    (signal) => {
      if (!itemId) return Promise.resolve(null);
      return api<CatalogItemDetail>(`/api/catalog/${encodeURIComponent(itemId)}`, { signal })
        .then(normalizeCatalogItemDetail)
        .then((detail) => {
          rememberItems([detail]);
          return detail;
        });
    },
    [itemId],
  );
  const detail = itemId ? detailState.data : null;

  const openItem = (id: Id) => navigate(`catalog/item/${encodeURIComponent(text(id))}`);
  const closeDrawer = () => navigate('catalog');

  const [drawerQty, setDrawerQty] = useState<number | null>(1);
  useEffect(() => {
    setDrawerQty(1);
  }, [itemId]);

  const drawerQtyValue = drawerQty ?? 0;
  const drawerSend = () => {
    navigate(`sparrow?items=${encodeURIComponent(`${itemId}:${drawerQtyValue}`)}`);
  };
  const drawerGrant = () => {
    if (!detail) return;
    setGrantItems([{ id: detail.id, name: detail.name, count: drawerQtyValue, category: detail.category, rarity: detail.rarity, icon_url: detail.icon_url }]);
  };

  const totalFromMeta = metaState.data?.total ?? null;
  const allCount = totalFromMeta ?? (filtersActive ? null : total);
  const refetch = () => {
    setRefreshTick((t) => t + 1);
    metaState.reload(false);
  };

  return (
    <div className="catalog-page gw-cat">
      <header className="gw-cat-mast">
        <div className="gw-cat-mast-main">
          <h1 className="gw-cat-title">Game Catalog</h1>
          <p className="gw-cat-sub">Browse authored items and characters, inspect every variant, then send or grant them.</p>
        </div>
        <div className="gw-cat-mast-side">
          {totalFromMeta !== null ? (
            <div className="gw-cat-total">
              <strong>{fmtNumber(totalFromMeta, true)}</strong>
              <span>items indexed</span>
            </div>
          ) : null}
          <details className="cat-disclosure catalog-prov gw-cat-prov">
            <summary>
              <Icon name="database" size={14} />
              Catalog source &amp; assets
            </summary>
            <div className="cat-disclosure-body">
              {metaState.data?.provenance ? (
                <dl className="cat-prov-grid">
                  <dt>Source</dt>
                  <dd className="mono">{metaState.data.provenance.source}</dd>
                  <dt>Generated</dt>
                  <dd>{fmtDateTime(metaState.data.provenance.generated_at_ms)}</dd>
                  <dt>Extracted assets</dt>
                  <dd>{metaState.data.provenance.assets_extracted ? 'available — icons served from /api/catalog/assets' : 'not extracted yet — every item shows its fallback tile'}</dd>
                </dl>
              ) : (
                <p className="fine-print">No provenance metadata was reported by this build.</p>
              )}
              {metaState.error ? <p className="fine-print fine-warn">Catalog metadata unavailable: {metaState.error.message}</p> : null}
              {metaState.data?.provenance && metaState.data.provenance.notes.length > 0 ? (
                <ul className="note-list">
                  {metaState.data.provenance.notes.map((n, i) => (
                    <li key={i}>{n}</li>
                  ))}
                </ul>
              ) : null}
              <button type="button" className="link-btn" onClick={refetch}>
                <Icon name="refresh" size={13} /> Reload catalog metadata
              </button>
            </div>
          </details>
        </div>
      </header>

      <CapabilityNotice id="catalog" />
      {catalogBlocked ? (
        <InlineAlert tone="warn" icon="ban" compact title="Catalog capability unavailable">
          The backend reports the catalog capability as unavailable in this build.
        </InlineAlert>
      ) : null}

      <nav className="gw-cat-rail" aria-label="Catalog categories">
        <button
          type="button"
          className={cx('gw-cat-pill', category === '' && 'is-active')}
          aria-pressed={category === ''}
          onClick={() => setCategory('')}
        >
          <Icon name="grid" size={14} />
          <span className="gw-cat-pill-label">All items</span>
          <span className="gw-cat-pill-count">{allCount !== null ? fmtNumber(allCount, true) : '—'}</span>
        </button>
        {categoryNav.map((c) => (
          <button
            key={c.id}
            type="button"
            className={cx('gw-cat-pill', c.count === 0 && 'is-zero', category === c.id && 'is-active')}
            aria-pressed={category === c.id}
            onClick={() => setCategory(category === c.id ? '' : c.id)}
            title={`${c.label} — ${fmtNumber(c.count, true)} item${c.count === 1 ? '' : 's'}${c.count === 0 ? ' (no items in this build)' : ''}`}
          >
            <Icon name={categoryIcon(c.id)} size={14} />
            <span className="gw-cat-pill-label">{c.label}</span>
            <span className="gw-cat-pill-count">{fmtNumber(c.count, true)}</span>
          </button>
        ))}
      </nav>

      <div className="gw-cat-bar">
        <div className="search-input search-input-lg gw-cat-search">
          <Icon name="search" size={16} />
          <input
            className="input"
            type="search"
            placeholder="Search by name, description or item ID…"
            aria-label="Search catalog by name or item ID"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            autoComplete="off"
            spellCheck={false}
          />
          {query ? (
            <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label="Clear catalog search">
              <Icon name="close" size={13} />
            </button>
          ) : null}
        </div>

        <div className="gw-cat-filters">
          <label className="filter-select gw-cat-select">
            <span className="sr-only">Rarity</span>
            <select className="select" value={rarity} onChange={(e) => setRarity(e.target.value)}>
              <option value="">All rarities</option>
              {rarityOptions.map((r) => (
                <option key={r} value={String(r)}>
                  {rarityLabel(r)}
                </option>
              ))}
              {rarity !== '' && !rarityOptions.some((r) => String(r) === rarity) ? <option value={rarity}>{rarityLabel(Number(rarity))}</option> : null}
            </select>
            <Icon name="chevronDown" size={14} className="select-caret" />
          </label>

          <label className="filter-select gw-cat-select">
            <span className="sr-only">Sort order</span>
            <select className="select" value={sort} onChange={(e) => setSort(e.target.value as 'name' | 'id' | 'rarity')}>
              <option value="name">Sort: Name (A–Z)</option>
              <option value="id">Sort: Item ID</option>
              <option value="rarity">Sort: Rarity</option>
            </select>
            <Icon name="chevronDown" size={14} className="select-caret" />
          </label>

          {view === 'grid' ? (
            <button
              type="button"
              className={cx('gw-cat-toggle', groupVariants && 'is-on')}
              aria-pressed={groupVariants}
              onClick={() => setGroupVariants((v) => !v)}
              title="Group same-name items on this page into one card (1 base item + additional variants). Every item ID stays selectable in the card and the drawer. Pagination remains item-based."
            >
              <Icon name="layers" size={14} />
              <span>Group variants</span>
              <span className="gw-cat-toggle-state">{groupVariants ? 'On' : 'Off'}</span>
            </button>
          ) : null}

          <div className="gw-cat-view">
            <Segmented
              ariaLabel="Catalog layout"
              value={view}
              onChange={setView}
              options={[
                { value: 'grid', label: 'Cards', icon: 'grid' },
                { value: 'list', label: 'List', icon: 'list' },
              ]}
            />
          </div>
        </div>
      </div>

      <div className="gw-cat-resultbar">
        <span className="gw-cat-result-count">
          {loading ? (
            'Loading catalog…'
          ) : (
            <>
              Showing <strong>{fmtNumber(items.length, true)}</strong> of <strong>{fmtNumber(total, true)}</strong> items
              {view === 'grid' && groupVariants ? (
                <>
                  {' '}· <strong>{fmtNumber(groups.length, true)}</strong> group{groups.length === 1 ? '' : 's'} covering{' '}
                  <strong>{fmtNumber(items.length, true)}</strong> items
                  {groupedVariants > 0 ? (
                    <>
                      {' '}· <strong>{fmtNumber(groupedVariants, true)}</strong> additional variant{groupedVariants === 1 ? '' : 's'} folded in
                    </>
                  ) : null}
                </>
              ) : null}
            </>
          )}
        </span>
        {filtersActive ? (
          <button type="button" className="gw-cat-clear" onClick={clearFilters}>
            <Icon name="close" size={12} /> Clear filters
          </button>
        ) : null}
      </div>

      {!loading && !error && view === 'grid' && groupVariants ? (
        <p className="gw-cat-note">
          <Icon name="info" size={13} />
          Grouping only combines same-name items on the current page. Pagination stays item-based ({PAGE_SIZE} individual items per page), so a group can continue on the next page.
        </p>
      ) : null}

      {loading ? (
        view === 'grid' ? (
          <div className="gw-cat-grid" aria-hidden="true">
            {Array.from({ length: 12 }, (_, i) => (
              <div className="gw-card gw-card-skeleton" key={i}>
                <div className="gw-card-art">
                  <Skeleton className="sk-fill" />
                </div>
                <div className="gw-card-info">
                  <Skeleton className="sk-w-70 sk-h-12" />
                  <Skeleton className="sk-w-40 sk-h-10 sk-mt-sm" />
                </div>
              </div>
            ))}
          </div>
        ) : (
          <Card flush>
            <div className="skeleton-rows" aria-hidden="true">
              {Array.from({ length: 8 }, (_, i) => (
                <div className="skeleton-row" key={i}>
                  <Skeleton className="sk-w-40" />
                  <Skeleton className="sk-w-20" />
                  <Skeleton className="sk-w-25" />
                  <Skeleton className="sk-w-15" />
                </div>
              ))}
            </div>
          </Card>
        )
      ) : error ? (
        <ErrorState error={error} onRetry={() => setRefreshTick((t) => t + 1)} title="Could not load the catalog" />
      ) : items.length === 0 ? (
        <div className="card gw-cat-empty">
          <EmptyState
            icon="book"
            title="No catalog items match these filters"
            hint={filtersActive ? 'Try a different search term, category or rarity.' : 'The catalog endpoint returned no items. Check that the dataset is present on the server.'}
            action={
              filtersActive ? (
                <button type="button" className="btn btn-sm" onClick={clearFilters}>
                  Clear filters
                </button>
              ) : undefined
            }
          />
        </div>
      ) : view === 'grid' ? (
        <div className="gw-cat-grid">
          {groups.map((group) => {
            const base = group.items[0];
            const variantCount = group.items.length;
            const cover = group.items.find((it) => safeIconUrl(it.icon_url) !== null) ?? base;
            const key = text(base.id);
            const selectedInGroup = group.items.filter((it) => selected.has(text(it.id))).length;
            const allSelected = selectedInGroup === variantCount;
            const someSelected = selectedInGroup > 0 && !allSelected;
            const isPortrait = base.category === 'characters';
            const name = group.name;
            const tone = rarityTone(base.rarity);
            const grouped = variantCount > 1;
            return (
              <article
                className={cx(
                  'gw-card',
                  `rarity-${tone}`,
                  isPortrait && 'is-portrait',
                  grouped && 'is-grouped',
                  allSelected && 'is-selected',
                  someSelected && 'is-partial',
                )}
                key={group.key}
              >
                <div className="gw-card-art">
                  <button
                    type="button"
                    className="gw-card-art-btn"
                    onClick={() => openItem(base.id)}
                    aria-label={`Open details for ${name}`}
                    title={base.description ? `${name} — ${base.description}` : name}
                  >
                    <ItemIcon item={cover} size="lg" portrait={isPortrait} className="gw-card-icon" />
                  </button>

                  <span className="gw-card-rarity" title={`${rarityLabel(base.rarity)}${base.name ? ` · ${name}` : ''}`}>
                    <span className="rarity-diamond" aria-hidden="true" />
                    {rarityLabel(base.rarity)}
                  </span>

                  <div className="gw-card-check">
                    <TriCheckbox
                      checked={allSelected}
                      indeterminate={someSelected}
                      onChange={() => toggleGroupSelect(group)}
                      label={grouped ? `Select all ${variantCount} items named ${name}` : `Select ${name}`}
                      title={
                        grouped
                          ? allSelected
                            ? `Remove all ${variantCount} items in this group from selection`
                            : `Add all ${variantCount} items in this group to selection`
                          : allSelected
                            ? 'Remove from selection'
                            : 'Add to selection'
                      }
                    />
                  </div>

                  {allSelected ? (
                    <span className="gw-card-state">
                      <Icon name="check" size={11} /> Selected
                    </span>
                  ) : someSelected ? (
                    <span className="gw-card-state is-partial" title={`${selectedInGroup} of ${variantCount} items in this group are selected`}>
                      {selectedInGroup} of {variantCount}
                    </span>
                  ) : null}

                  {grouped ? (
                    <span
                      className="gw-card-variants"
                      title={`${variantCount} items in this group — 1 base item + ${variantCount - 1} additional variant${variantCount - 1 === 1 ? '' : 's'} with these IDs: ${group.items.map((it) => `#${text(it.id)}`).join(', ')}`}
                    >
                      <Icon name="layers" size={11} />
                      {variantCount} items
                    </span>
                  ) : null}
                </div>

                <div className="gw-card-info">
                  <button
                    type="button"
                    className="gw-card-name"
                    onClick={() => openItem(base.id)}
                    title={base.description ? `${name} — ${base.description}` : name}
                  >
                    {name}
                  </button>
                  <div className="gw-card-meta">
                    <span className="gw-card-cat" title={categoryLabel(base.category, categoryOptions)}>
                      {categoryLabel(base.category, categoryOptions)}
                    </span>
                    <span className="gw-card-id mono" title={`Item ID #${key}`}>
                      #{key}
                    </span>
                  </div>
                  {grouped ? (
                    <div className="gw-card-foot">
                      <span
                        className="gw-card-varids mono"
                        title={`Item IDs in this group: ${group.items.map((it) => `#${text(it.id)}`).join(', ')}`}
                      >
                        {group.items
                          .slice(0, 4)
                          .map((it) => `#${text(it.id)}`)
                          .join(' · ')}
                        {variantCount > 4 ? ` +${variantCount - 4}` : ''}
                      </span>
                      <button
                        type="button"
                        className="gw-card-open"
                        onClick={() => openItem(base.id)}
                        title={`Open item #${key} and its variant selector`}
                      >
                        Inspect all <Icon name="arrowRight" size={12} />
                      </button>
                    </div>
                  ) : null}
                </div>
              </article>
            );
          })}
        </div>
      ) : (
        <Card flush className="gw-cat-listcard">
          <div className="table-wrap">
            <table className="table table-hover gw-cat-table">
              <thead>
                <tr>
                  <th scope="col" className="col-check">
                    <span className="sr-only">Select</span>
                  </th>
                  <th scope="col">Item</th>
                  <th scope="col">Category</th>
                  <th scope="col">Rarity</th>
                  <th scope="col">Show type</th>
                  <th scope="col">Use type</th>
                  <th scope="col" className="num">Hold limit</th>
                  <th scope="col"><span className="sr-only">Open</span></th>
                </tr>
              </thead>
              <tbody>
                {items.map((item) => {
                  const key = text(item.id);
                  const isSelected = selected.has(key);
                  return (
                    <tr key={key} className={cx(isSelected && 'is-selected')}>
                      <td className="col-check">
                        <input type="checkbox" className="checkbox" checked={isSelected} onChange={() => toggleSelect(item)} aria-label={`Select ${item.name || `Item #${key}`}`} />
                      </td>
                      <td>
                        <span className="cell-item">
                          <ItemIcon item={item} size="sm" />
                          <span className="gw-cat-cell-text">
                            <button type="button" className="row-link gw-cat-row-link" onClick={() => openItem(item.id)}>
                              {item.name || `Item #${key}`}
                            </button>
                            <span className="cell-sub mono">#{key}</span>
                          </span>
                        </span>
                      </td>
                      <td>{categoryLabel(item.category, categoryOptions)}</td>
                      <td>
                        <RarityPill rarity={item.rarity} />
                      </td>
                      <td className="mono small">{item.show_type !== null ? item.show_type : '—'}</td>
                      <td className="mono small">{item.use_type !== null ? item.use_type : '—'}</td>
                      <td className="num mono">{item.hold_limit !== null ? fmtNumber(item.hold_limit, true) : '—'}</td>
                      <td className="cell-action">
                        <button type="button" className="icon-btn" onClick={() => openItem(item.id)} aria-label={`Open details for ${item.name || `Item #${key}`}`} title="Open details">
                          <Icon name="arrowUpRight" size={16} />
                        </button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </Card>
      )}

      {selected.size > 0 ? (
        <section className="tray catalog-tray gw-tray" aria-label="Selected catalog items" aria-live="polite">
          <div className="tray-head gw-tray-head">
            <div className="tray-head-text">
              <span className="tray-title gw-tray-title">
                Selection <span className="tray-count gw-tray-count">{selected.size}</span>
              </span>
              <span className="tray-sub gw-tray-sub">
                {selected.size} distinct item{selected.size === 1 ? '' : 's'} selected · {fmtNumber(selectionUnits, true)} unit{selectionUnits === 1 ? '' : 's'} for the next action
              </span>
            </div>
            <div className="tray-actions gw-tray-actions">
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={sendSelection}
                disabled={!staff}
                title={!staff ? 'Sending mail requires an owner, admin or game master role.' : 'Prefill Sparrow Post with these items'}
              >
                <Icon name="send" size={14} />
                Send via Sparrow Post
              </button>
              <button type="button" className="btn btn-sm" onClick={grantSelection} disabled={!canGrant} title={grantBlockedReason || 'Grant these items directly to an offline player'}>
                <Icon name="gift" size={14} />
                Grant selected (Dev Mode)
              </button>
              <button type="button" className="btn btn-sm btn-ghost" onClick={() => setSelected(new Map())}>
                <Icon name="trash" size={14} />
                Clear
              </button>
            </div>
          </div>
          <ul className="tray-list gw-tray-list">
            {selectionList.map(([key, sel]) => (
              <li key={key} className="tray-row gw-tray-row">
                <ItemIcon item={sel.item} size="xs" />
                <span className="tray-name gw-tray-name">
                  {sel.item.name || `Item #${key}`}
                  <span className="mono tray-id gw-tray-id" title={`Item ID #${key}`}> #{key}</span>
                </span>
                <NumberField
                  size="sm"
                  value={sel.count}
                  onChange={(v) => setSelectedCount(key, v ?? 1)}
                  integer
                  min={1}
                  max={9999}
                  ariaLabel={`Quantity for ${sel.item.name || `Item #${key}`}`}
                />
                <button type="button" className="icon-btn gw-tray-remove" onClick={() => removeSelected(key)} aria-label={`Remove ${sel.item.name || `Item #${key}`} from selection`}>
                  <Icon name="close" size={14} />
                </button>
              </li>
            ))}
          </ul>
          {!staff || !canGrant ? (
            <div className="tray-hints gw-tray-hints">
              {!staff ? <span className="tray-hint">Mail requires owner, admin or game master.</span> : null}
              {staff && !canGrant ? <span className="tray-hint">{grantBlockedReason}</span> : null}
            </div>
          ) : null}
        </section>
      ) : null}

      {!loading && !error && total > 0 ? (
        <div className="catalog-pagination gw-cat-pagination">
          {pageError ? (
            <InlineAlert tone="warn" compact>
              {pageError.message}
            </InlineAlert>
          ) : null}
          <Pagination
            offset={offset}
            limit={PAGE_SIZE}
            total={total}
            onOffset={(next) => {
              setOffset(Math.max(0, next));
              window.scrollTo({ top: 0, behavior: 'smooth' });
            }}
            busy={loading}
          />
        </div>
      ) : null}

      <ItemDrawer
        open={Boolean(itemId)}
        itemId={itemId}
        detail={detail}
        loading={detailState.loading}
        error={detailState.error}
        onRetry={() => detailState.reload(false)}
        onClose={closeDrawer}
        categoryOptions={categoryOptions}
        staff={staff}
        admin={admin}
        qty={drawerQty}
        onQty={setDrawerQty}
        onSend={drawerSend}
        onGrant={drawerGrant}
        grantBlockedReason={grantBlockedReason}
        onRelated={(id) => openItem(id)}
        selectedKeys={selectedKeys}
        onToggleItem={toggleSelect}
        onOpenItem={openItem}
        selectedCount={selected.get(itemId)?.count ?? null}
        onToggleSelect={() => {
          if (detail) toggleSelect(detail);
        }}
        isSelected={selected.has(itemId)}
      />

      {grantItems ? (
        <DevGrantDialog
          items={grantItems}
          gateway={gateway}
          gatewayUnknown={gatewayUnknown}
          onClose={() => setGrantItems(null)}
          onDone={() => {
            /* direct mutations change player saves, not the catalog; nothing to reload here */
          }}
        />
      ) : null}
    </div>
  );
}

function categoryLabel(id: string, options: { id: string; label: string }[]): string {
  const found = options.find((o) => o.id === id);
  return found ? found.label : titleCase(id || 'uncategorized');
}

function TriCheckbox({
  checked,
  indeterminate,
  onChange,
  label,
  title,
}: {
  checked: boolean;
  indeterminate: boolean;
  onChange: () => void;
  label: string;
  title: string;
}) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = indeterminate;
  }, [indeterminate]);
  return (
    <label className="cat-check gw-check" title={title} onClick={(e) => e.stopPropagation()}>
      <input ref={ref} type="checkbox" checked={checked} onChange={onChange} aria-label={label} />
      <span className="cat-check-box gw-check-box" aria-hidden="true">
        {indeterminate ? <span className="cat-check-dash" /> : <Icon name="check" size={12} />}
      </span>
    </label>
  );
}

/* ================================================================== */
/* Detail drawer                                                       */
/* ================================================================== */

/** Same-name variants discovered from the live catalog (exact display-name match only). */
function useNameVariants(detail: CatalogItemDetail | null): CatalogItem[] {
  const [variants, setVariants] = useState<CatalogItem[]>([]);
  const name = detail?.name ?? '';
  const detailId = detail ? text(detail.id) : '';

  useEffect(() => {
    let cancelled = false;
    if (!detail || !isGroupableName(name)) {
      setVariants([]);
      return;
    }
    api<CatalogPage>(`/api/catalog?q=${encodeURIComponent(name.trim())}&limit=200&sort=id`)
      .then((raw) => {
        if (cancelled) return;
        const page = normalizeCatalogPage(raw);
        const same = page.items.filter((it) => (it.name ?? '').trim() === name.trim());
        if (!same.some((it) => text(it.id) === detailId)) same.unshift(detail);
        same.sort((a, b) => compareIds(a.id, b.id));
        rememberItems(same);
        setVariants(same);
      })
      .catch(() => {
        if (!cancelled) setVariants([detail]);
      });
    return () => {
      cancelled = true;
    };
  }, [detail, name, detailId]);

  return variants;
}

function ItemDrawer({
  open,
  itemId,
  detail,
  loading,
  error,
  onRetry,
  onClose,
  categoryOptions,
  staff,
  admin,
  qty,
  onQty,
  onSend,
  onGrant,
  grantBlockedReason,
  onRelated,
  selectedKeys,
  onToggleItem,
  onOpenItem,
  selectedCount,
  onToggleSelect,
  isSelected,
}: {
  open: boolean;
  itemId: string;
  detail: CatalogItemDetail | null;
  loading: boolean;
  error: ApiError | null;
  onRetry: () => void;
  onClose: () => void;
  categoryOptions: { id: string; label: string }[];
  staff: boolean;
  admin: boolean;
  qty: number | null;
  onQty: (v: number | null) => void;
  onSend: () => void;
  onGrant: () => void;
  grantBlockedReason: string;
  onRelated: (id: Id) => void;
  selectedKeys: Set<string>;
  onToggleItem: (item: CatalogItem) => void;
  onOpenItem: (id: Id) => void;
  selectedCount: number | null;
  onToggleSelect: () => void;
  isSelected: boolean;
}) {
  const qtyValue = qty ?? 0;
  const qtyValid = Number.isInteger(qtyValue) && qtyValue >= 1;
  const iconMissing = detail ? safeIconUrl(detail.icon_url) === null : false;
  const variants = useNameVariants(detail);
  const variantGroup = variants.length > 1 ? variants : [];
  const isPortrait = detail?.category === 'characters';
  const allVariantsSelected = variantGroup.length > 0 && variantGroup.every((v) => selectedKeys.has(text(v.id)));

  return (
    <Modal
      open={open}
      onClose={onClose}
      variant="drawer"
      size="xl"
      bodyClassName="catalog-drawer-body gw-dossier-body"
      eyebrow={detail ? `${categoryLabel(detail.category, categoryOptions)} · Item #${text(detail.id)}` : 'Catalog item'}
      title={detail ? detail.name || `Item #${text(detail.id)}` : loading ? 'Loading item…' : `Item #${itemId}`}
      footer={
        detail ? (
          <>
            <span className="drawer-foot-note">
              {!staff ? 'Sending mail requires owner, admin or game master.' : !admin ? 'Direct grants require owner or admin.' : grantBlockedReason || 'Developer Mode actions are available.'}
            </span>
            <button type="button" className="btn" onClick={onSend} disabled={!staff || !qtyValid} title={!staff ? 'Requires owner, admin or game master' : 'Prefill Sparrow Post with this item'}>
              <Icon name="send" size={15} />
              Send via Sparrow Post
            </button>
            <button type="button" className="btn btn-primary" onClick={onGrant} disabled={!qtyValid || grantBlockedReason !== ''} title={grantBlockedReason || 'Grant this item directly to an offline player'}>
              <Icon name="gift" size={15} />
              Grant item (Dev Mode)
            </button>
          </>
        ) : undefined
      }
    >
      {loading && !detail ? (
        <div className="gw-dossier" aria-hidden="true">
          <div className="gw-dossier-hero">
            <div className="gw-plate gw-plate-skeleton">
              <Skeleton className="sk-fill" />
            </div>
            <div className="gw-dossier-facts">
              <Skeleton className="sk-w-50 sk-h-20" />
              <Skeleton className="sk-w-80 sk-h-12 sk-mt" />
              <Skeleton className="sk-w-70 sk-h-12 sk-mt-sm" />
              <Skeleton className="sk-w-60 sk-h-12 sk-mt-sm" />
            </div>
          </div>
          <Skeleton className="sk-h-32" />
          <Skeleton className="sk-h-12" />
          <Skeleton className="sk-h-12" />
        </div>
      ) : error && !detail ? (
        <ErrorState error={error} onRetry={onRetry} title="Could not load this item" />
      ) : detail ? (
        <div className="gw-dossier">
          {error ? (
            <InlineAlert tone="warn" compact>
              Refresh failed: {error.message}
            </InlineAlert>
          ) : null}

          <div className={cx('gw-dossier-hero', isPortrait && 'is-portrait', `rarity-${rarityTone(detail.rarity)}`)}>
            <figure className="gw-plate">
              <div className="gw-plate-frame">
                <ItemIcon item={detail} size="xl" portrait={isPortrait} className="gw-plate-icon" />
              </div>
              <figcaption className="gw-plate-cap">
                <span className="gw-plate-rar">
                  <span className="rarity-diamond" aria-hidden="true" />
                  {rarityLabel(detail.rarity)}
                </span>
                <span className="gw-plate-id mono">#{text(detail.id)}</span>
              </figcaption>
            </figure>

            <div className="gw-dossier-facts">
              <dl className="gw-facts">
                <div className="gw-fact">
                  <dt>Category</dt>
                  <dd>{categoryLabel(detail.category, categoryOptions)}</dd>
                </div>
                <div className="gw-fact">
                  <dt>Rarity</dt>
                  <dd>
                    <RarityPill rarity={detail.rarity} />
                  </dd>
                </div>
                {detail.show_type !== null ? (
                  <div className="gw-fact">
                    <dt>Show type</dt>
                    <dd className="mono">{detail.show_type}</dd>
                  </div>
                ) : null}
                {detail.use_type !== null ? (
                  <div className="gw-fact">
                    <dt>Use type</dt>
                    <dd className="mono">{detail.use_type}</dd>
                  </div>
                ) : null}
                {detail.hold_limit !== null ? (
                  <div className="gw-fact">
                    <dt>Hold limit</dt>
                    <dd className="mono">{fmtNumber(detail.hold_limit, true)}</dd>
                  </div>
                ) : null}
                <div className="gw-fact">
                  <dt>Item ID</dt>
                  <dd className="gw-fact-id">
                    <span className="mono">#{text(detail.id)}</span>
                    <CopyButton value={text(detail.id)} label="item ID" />
                  </dd>
                </div>
              </dl>

              <p className="gw-dossier-desc">{detail.description || 'No description is recorded for this item in the authored or enriched data.'}</p>
              {iconMissing ? (
                <p className="fine-print gw-icon-note">
                  <Icon name="info" size={13} /> No extracted icon asset is mapped to this item — the fallback tile is shown deliberately.
                </p>
              ) : null}
            </div>
          </div>

          <div className="gw-dossier-actions">
            <div className="gw-qty">
              <label className="field-label" htmlFor="drawer-qty">
                Quantity
              </label>
              <NumberField id="drawer-qty" size="sm" value={qty} onChange={onQty} integer min={1} max={9999} />
            </div>
            <button type="button" className={cx('btn btn-sm gw-selbtn', isSelected && 'btn-active')} onClick={onToggleSelect} aria-pressed={isSelected}>
              <Icon name={isSelected ? 'check' : 'plus'} size={14} />
              {isSelected ? `In selection${selectedCount ? ` (${selectedCount})` : ''}` : 'Add to selection'}
            </button>
            <span className="gw-qty-hint">Quantity applies to Send and Grant.</span>
          </div>

          {variantGroup.length > 1 ? (
            <section className="gw-variants" aria-label="Items sharing this name">
              <div className="gw-variants-head">
                <div>
                  <h3 className="gw-section-title">Items sharing this name</h3>
                  <p className="gw-section-sub">
                    {variantGroup.length} distinct item IDs share the exact display name “{detail.name}” — 1 base item and {variantGroup.length - 1} additional
                    variant{variantGroup.length - 1 === 1 ? '' : 's'}. Opening one inspects that exact item; each ID can be selected separately.
                  </p>
                </div>
                <button
                  type="button"
                  className={cx('gw-cat-toggle gw-cat-toggle-sm', allVariantsSelected && 'is-on')}
                  aria-pressed={allVariantsSelected}
                  onClick={() => {
                    const anyMissing = variantGroup.some((v) => !selectedKeys.has(text(v.id)));
                    if (anyMissing) {
                      for (const v of variantGroup) if (!selectedKeys.has(text(v.id))) onToggleItem(v);
                    } else {
                      for (const v of variantGroup) if (selectedKeys.has(text(v.id))) onToggleItem(v);
                    }
                  }}
                >
                  <Icon name={allVariantsSelected ? 'check' : 'plus'} size={13} />
                  {allVariantsSelected ? 'All selected' : `Select all ${variantGroup.length} items`}
                </button>
              </div>
              <ul className="gw-variant-list">
                {variantGroup.map((v) => {
                  const vKey = text(v.id);
                  const current = vKey === text(detail.id);
                  const vSelected = selectedKeys.has(vKey);
                  return (
                    <li key={vKey} className={cx('gw-variant', current && 'is-current')}>
                      <button
                        type="button"
                        className="gw-variant-main"
                        onClick={() => onOpenItem(v.id)}
                        aria-current={current ? 'true' : undefined}
                        title={`Inspect item #${vKey}`}
                      >
                        <ItemIcon item={v} size="xs" />
                        <span className="gw-variant-id mono">#{vKey}</span>
                        <span className="gw-variant-desc">{v.description || 'No description recorded for this variant.'}</span>
                        <RarityPill rarity={v.rarity} />
                        {current ? <span className="gw-variant-here">Viewing</span> : <Icon name="chevronRight" size={14} />}
                      </button>
                      <button
                        type="button"
                        className={cx('gw-variant-sel', vSelected && 'is-on')}
                        aria-pressed={vSelected}
                        aria-label={vSelected ? `Remove variant #${vKey} from selection` : `Add variant #${vKey} to selection`}
                        title={vSelected ? 'Remove this variant from selection' : 'Add this variant to selection'}
                        onClick={() => onToggleItem(v)}
                      >
                        <Icon name={vSelected ? 'check' : 'plus'} size={14} />
                      </button>
                    </li>
                  );
                })}
              </ul>
            </section>
          ) : null}

          {detail.related.length > 0 ? (
            <section className="gw-dossier-section">
              <h3 className="gw-section-title">Related items</h3>
              <div className="gw-related">
                {detail.related.map((rel, i) => (
                  <button type="button" className="gw-related-chip" key={`${text(rel.id)}-${i}`} onClick={() => onRelated(rel.id)}>
                    <Icon name="arrowUpRight" size={12} />
                    <span className="gw-related-name">{rel.name || `Item #${text(rel.id)}`}</span>
                    <span className="mono gw-related-id">#{text(rel.id)}</span>
                  </button>
                ))}
              </div>
            </section>
          ) : null}

          <section className="gw-dossier-section">
            <h3 className="gw-section-title">Provenance &amp; asset resolution</h3>
            <div className="gw-record-body">
              {detail.provenance === null || detail.provenance === undefined || detail.provenance === '' ? (
                <span className="dv-empty">No provenance metadata is recorded for this item.</span>
              ) : (
                <DataValue value={detail.provenance} />
              )}
            </div>
          </section>

          <details className="cat-disclosure gw-disc">
            <summary>
              <Icon name="layers" size={14} />
              Recorded fields
            </summary>
            <div className="cat-disclosure-body gw-disc-body">
              <DataValue value={detail.fields} empty="No extended fields are recorded for this item." />
            </div>
          </details>

          <div className="drawer-foot-links gw-dossier-links">
            <a className="link-btn" href={routeHref('players')} onClick={onClose}>
              <Icon name="users" size={13} /> Players
            </a>
            <a className="link-btn" href={routeHref('sparrow')} onClick={onClose}>
              <Icon name="send" size={13} /> Sparrow Post
            </a>
          </div>
        </div>
      ) : null}
    </Modal>
  );
}

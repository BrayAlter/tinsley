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
import { cx, fmtDateTime, fmtNumber, text } from '../format';
import { Icon } from '../components/Icons';
import { ItemIcon, RarityPill, safeIconUrl } from '../components/CatalogBits';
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
  PageHeader,
  Pagination,
  Pill,
  Segmented,
  Skeleton,
  SubHead,
} from '../components/ui';

const PAGE_SIZE = 48;

interface SelectionEntry {
  item: CatalogItem;
  count: number;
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
    const seen = new Map<string, string>();
    for (const it of items) if (!seen.has(it.category)) seen.set(it.category, it.category);
    return Array.from(seen.entries()).map(([id, label]) => ({ id, label, count: 0 }));
  }, [metaState.data, items]);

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
  const selectionList = useMemo(() => Array.from(selected.entries()), [selected]);
  const selectionUnits = selectionList.reduce((sum, [, s]) => sum + (s.count || 0), 0);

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

  return (
    <>
      <PageHeader
        eyebrow="World"
        title="Game Catalog"
        description="Authored item data merged with local enrichment. Icons come from locally extracted assets only — items without an asset render an explicit fallback tile, never an invented image."
        meta={
          <>
            {totalFromMeta !== null ? <span className="meta-stamp">Catalog total {fmtNumber(totalFromMeta, true)} items</span> : null}
            {metaState.data?.provenance ? (
              <span className="meta-stamp">
                Source <span className="mono">{metaState.data.provenance.source}</span> · Generated {fmtDateTime(metaState.data.provenance.generated_at_ms)} · Assets{' '}
                {metaState.data.provenance.assets_extracted ? 'extracted' : 'not extracted'}
              </span>
            ) : null}
            {metaState.error ? <span className="meta-stamp meta-warn">Catalog metadata unavailable: {metaState.error.message}</span> : null}
          </>
        }
      />

      <CapabilityNotice id="catalog" />
      {catalogBlocked ? (
        <InlineAlert tone="warn" icon="ban" compact title="Catalog capability unavailable">
          The backend reports the catalog capability as unavailable in this build.
        </InlineAlert>
      ) : null}

      {metaState.data?.provenance && metaState.data.provenance.notes.length > 0 ? (
        <details className="disclosure prov-disclosure">
          <summary>
            <Icon name="info" size={14} />
            Provenance &amp; asset notes ({metaState.data.provenance.notes.length})
          </summary>
          <ul className="note-list">
            {metaState.data.provenance.notes.map((n, i) => (
              <li key={i}>{n}</li>
            ))}
          </ul>
        </details>
      ) : null}

      <div className="catalog-toolbar">
        <div className="search-input search-input-lg catalog-search">
          <Icon name="search" size={16} />
          <input
            className="input"
            type="search"
            placeholder="Search catalog by name or item ID…"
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

        <label className="filter-select">
          <span className="sr-only">Category</span>
          <select className="select" value={category} onChange={(e) => setCategory(e.target.value)}>
            <option value="">All categories</option>
            {categoryOptions.map((c) => (
              <option key={c.id} value={c.id}>
                {c.label}
                {c.count ? ` (${fmtNumber(c.count, true)})` : ''}
              </option>
            ))}
            {category && !categoryOptions.some((c) => c.id === category) ? <option value={category}>{category}</option> : null}
          </select>
          <Icon name="chevronDown" size={14} className="select-caret" />
        </label>

        <label className="filter-select">
          <span className="sr-only">Rarity</span>
          <select className="select" value={rarity} onChange={(e) => setRarity(e.target.value)}>
            <option value="">All rarities</option>
            {rarityOptions.map((r) => (
              <option key={r} value={String(r)}>
                Rarity {r}
              </option>
            ))}
            {rarity !== '' && !rarityOptions.some((r) => String(r) === rarity) ? <option value={rarity}>Rarity {rarity}</option> : null}
          </select>
          <Icon name="chevronDown" size={14} className="select-caret" />
        </label>

        <label className="filter-select">
          <span className="sr-only">Sort order</span>
          <select className="select" value={sort} onChange={(e) => setSort(e.target.value as 'name' | 'id' | 'rarity')}>
            <option value="name">Sort: Name (A–Z)</option>
            <option value="id">Sort: Item ID</option>
            <option value="rarity">Sort: Rarity</option>
          </select>
          <Icon name="chevronDown" size={14} className="select-caret" />
        </label>

        <div className="catalog-toolbar-end">
          <Segmented
            ariaLabel="Catalog layout"
            value={view}
            onChange={setView}
            options={[
              { value: 'grid', label: 'Grid', icon: 'grid' },
              { value: 'list', label: 'List', icon: 'list' },
            ]}
          />
        </div>
      </div>

      <div className="result-bar">
        <span className="result-count">
          {loading ? 'Loading catalog…' : (
            <>
              Showing <strong>{fmtNumber(items.length, true)}</strong> of <strong>{fmtNumber(total, true)}</strong> items
            </>
          )}
        </span>
        {filtersActive ? (
          <button type="button" className="link-btn" onClick={clearFilters}>
            Clear filters
          </button>
        ) : null}
      </div>

      {selected.size > 0 ? (
        <section className="tray" aria-label="Selected catalog items">
          <div className="tray-head">
            <div className="tray-head-text">
              <span className="eyebrow">Selection</span>
              <span className="tray-title">
                {selected.size} item{selected.size === 1 ? '' : 's'} · {fmtNumber(selectionUnits, true)} unit{selectionUnits === 1 ? '' : 's'}
              </span>
            </div>
            <button type="button" className="btn btn-sm btn-ghost" onClick={() => setSelected(new Map())}>
              <Icon name="trash" size={14} />
              Clear selection
            </button>
          </div>
          <ul className="tray-list">
            {selectionList.map(([key, sel]) => (
              <li key={key} className="tray-row">
                <ItemIcon item={sel.item} size="xs" />
                <span className="tray-name">
                  {sel.item.name || `Item #${key}`}
                  <span className="mono muted-text small"> #{key}</span>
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
                <button type="button" className="icon-btn" onClick={() => removeSelected(key)} aria-label={`Remove ${sel.item.name || `Item #${key}`} from selection`}>
                  <Icon name="close" size={14} />
                </button>
              </li>
            ))}
          </ul>
          <div className="tray-actions">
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
            {!staff ? <span className="tray-hint">Mail requires owner, admin or game master.</span> : null}
            {staff && !canGrant ? <span className="tray-hint">{grantBlockedReason}</span> : null}
          </div>
        </section>
      ) : null}

      {loading ? (
        view === 'grid' ? (
          <div className="cat-grid" aria-hidden="true">
            {Array.from({ length: 8 }, (_, i) => (
              <div className="cat-card cat-card-skeleton" key={i}>
                <div className="cat-card-top">
                  <Skeleton className="sk-square" />
                  <div className="grow">
                    <Skeleton className="sk-w-70 sk-h-14" />
                    <Skeleton className="sk-w-40 sk-mt" />
                  </div>
                </div>
                <Skeleton className="sk-h-10 sk-mt" />
                <Skeleton className="sk-w-60 sk-h-10 sk-mt-sm" />
              </div>
            ))}
          </div>
        ) : (
          <div className="card">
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
          </div>
        )
      ) : error ? (
        <ErrorState error={error} onRetry={() => setRefreshTick((t) => t + 1)} title="Could not load the catalog" />
      ) : items.length === 0 ? (
        <div className="card">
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
        <div className="cat-grid">
          {items.map((item) => {
            const key = text(item.id);
            const isSelected = selected.has(key);
            return (
              <article className={cx('cat-card', isSelected && 'is-selected')} key={key}>
                <div className="cat-card-top">
                  <button type="button" className="cat-card-icon-btn" onClick={() => openItem(item.id)} aria-label={`Open details for ${item.name || `Item #${key}`}`}>
                    <ItemIcon item={item} size="md" />
                  </button>
                  <div className="cat-card-head">
                    <button type="button" className="cat-card-title" onClick={() => openItem(item.id)} title={item.name || `Item #${key}`}>
                      {item.name || `Item #${key}`}
                    </button>
                    <div className="cat-card-meta">
                      <span className="mono">#{key}</span>
                      <span className="sep">·</span>
                      <span>{categoryLabel(item.category, categoryOptions)}</span>
                    </div>
                  </div>
                  <label className="check" title={isSelected ? 'Remove from selection' : 'Add to selection'}>
                    <input type="checkbox" checked={isSelected} onChange={() => toggleSelect(item)} aria-label={`Select ${item.name || `Item #${key}`}`} />
                  </label>
                </div>
                <p className="cat-card-desc">{item.description || 'No description recorded for this item.'}</p>
                <div className="cat-card-foot">
                  <RarityPill rarity={item.rarity} />
                  <button type="button" className="link-btn" onClick={() => openItem(item.id)}>
                    Details <Icon name="arrowRight" size={13} />
                  </button>
                </div>
              </article>
            );
          })}
        </div>
      ) : (
        <Card flush>
          <div className="table-wrap">
            <table className="table table-hover cat-table">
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
                          <ItemIcon item={item} size="xs" />
                          <span>
                            <button type="button" className="row-link" onClick={() => openItem(item.id)}>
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

      {!loading && !error && total > 0 ? (
        <div className="catalog-pagination">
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
    </>
  );
}

function categoryLabel(id: string, options: { id: string; label: string }[]): string {
  const found = options.find((o) => o.id === id);
  return found ? found.label : id || 'uncategorized';
}

/* ================================================================== */
/* Detail drawer                                                       */
/* ================================================================== */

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
  selectedCount: number | null;
  onToggleSelect: () => void;
  isSelected: boolean;
}) {
  const qtyValue = qty ?? 0;
  const qtyValid = Number.isInteger(qtyValue) && qtyValue >= 1;
  const iconMissing = detail ? safeIconUrl(detail.icon_url) === null : false;

  return (
    <Modal
      open={open}
      onClose={onClose}
      variant="drawer"
      size="lg"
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
        <div className="stack" aria-hidden="true">
          <div className="drawer-hero">
            <Skeleton className="sk-square-lg" />
            <div className="grow">
              <Skeleton className="sk-w-60 sk-h-20" />
              <Skeleton className="sk-w-30 sk-mt" />
              <Skeleton className="sk-w-80 sk-mt" />
            </div>
          </div>
          <Skeleton className="sk-h-12" />
          <Skeleton className="sk-h-12" />
          <Skeleton className="sk-h-12" />
        </div>
      ) : error && !detail ? (
        <ErrorState error={error} onRetry={onRetry} title="Could not load this item" />
      ) : detail ? (
        <div className="stack drawer-stack">
          {error ? (
            <InlineAlert tone="warn" compact>
              Refresh failed: {error.message}
            </InlineAlert>
          ) : null}

          <div className="drawer-hero">
            <ItemIcon item={detail} size="xl" />
            <div className="drawer-hero-text">
              <h3 className="drawer-name">{detail.name || `Item #${text(detail.id)}`}</h3>
              <div className="drawer-id">
                <span className="mono">#{text(detail.id)}</span>
                <CopyButton value={text(detail.id)} label="item ID" />
              </div>
              <div className="pill-row">
                <Pill tone="muted">{categoryLabel(detail.category, categoryOptions)}</Pill>
                <RarityPill rarity={detail.rarity} />
                {detail.show_type !== null ? <Pill tone="muted">Show type · <span className="mono">{detail.show_type}</span></Pill> : null}
                {detail.use_type !== null ? <Pill tone="muted">Use type · <span className="mono">{detail.use_type}</span></Pill> : null}
                {detail.hold_limit !== null ? <Pill tone="muted">Hold limit · <span className="mono">{fmtNumber(detail.hold_limit, true)}</span></Pill> : null}
              </div>
            </div>
          </div>

          {iconMissing ? (
            <p className="fine-print">
              <Icon name="info" size={13} /> No extracted icon asset is mapped to this item. The fallback tile is shown deliberately: Tinsley ships local asset
              extraction only, and missing mappings stay visible rather than being substituted with internet imagery.
            </p>
          ) : null}

          <p className="drawer-desc">{detail.description || 'No description is recorded for this item in the authored or enriched data.'}</p>

          <div className="drawer-actions">
            <div>
              <label className="field-label" htmlFor="drawer-qty">
                Quantity
              </label>
              <NumberField id="drawer-qty" size="sm" value={qty} onChange={onQty} integer min={1} max={9999} />
            </div>
            <button type="button" className={cx('btn btn-sm', isSelected && 'btn-active')} onClick={onToggleSelect} aria-pressed={isSelected}>
              <Icon name={isSelected ? 'check' : 'plus'} size={14} />
              {isSelected ? `In selection${selectedCount ? ` (${selectedCount})` : ''}` : 'Add to selection'}
            </button>
          </div>

          <div>
            <SubHead title="Recorded fields" hint="Extended fields exactly as reported by the catalog entry." />
            <div className="panel-inset">
              <DataValue value={detail.fields} empty="No extended fields are recorded for this item." />
            </div>
          </div>

          {detail.related.length > 0 ? (
            <div>
              <SubHead title={`Related items (${detail.related.length})`} />
              <div className="chip-row">
                {detail.related.map((rel, i) => (
                  <button type="button" className="chip chip-btn" key={`${text(rel.id)}-${i}`} onClick={() => onRelated(rel.id)}>
                    {rel.name || `Item #${text(rel.id)}`}
                    <span className="mono muted-text small">{text(rel.id)}</span>
                  </button>
                ))}
              </div>
            </div>
          ) : null}

          <div>
            <SubHead title="Provenance" hint="Where this record came from and how its assets were resolved." />
            <div className="panel-inset">
              {detail.provenance === null || detail.provenance === undefined || detail.provenance === '' ? (
                <span className="dv-empty">No provenance metadata is recorded for this item.</span>
              ) : (
                <DataValue value={detail.provenance} />
              )}
            </div>
          </div>

          <div className="drawer-foot-links">
            <a className="link-btn" href={routeHref(`players`)} onClick={onClose}>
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

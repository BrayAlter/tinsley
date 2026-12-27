import { useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { api, toApiError } from '../api';
import { useAsync, useDebounced } from '../hooks';
import {
  normalizeCatalogItem,
  normalizePlayerDetail,
  normalizePlayerList,
  normalizeServices,
  normalizeTeam,
} from '../normalize';
import { deriveGateway, DEV_CONFIRM_TOKEN, DEV_ITEM_COUNT_MAX, DEV_WALLET_DELTA_MAX, devItemsPath, devWalletPath, gatewayBlockReason, coerceItemId, walletDelta } from '../dev';
import type { GatewayState } from '../dev';
import { fallbackItemLabel, itemKey, rememberItems } from '../names';
import type { CatalogItem, Id, PlayerDetail, PlayerListResponse, PlayerSummary, ServiceStatus } from '../types';
import { routeHref, encodePath } from '../router';
import type { Route } from '../router';
import { featureBlocks, findCapability, isAdminRole, isStaffRole, useSession } from '../session';
import {
  cx,
  fmtBytes,
  fmtDateTime,
  fmtNumber,
  fmtRelative,
  initials,
  text,
} from '../format';
import { Icon } from '../components/Icons';
import { BrandEmblem } from '../components/Brand';
import { ItemIcon, ItemPicker, rarityLabel, rarityTone } from '../components/CatalogBits';
import { NumberField } from '../components/NumberField';
import { Modal } from '../components/Modal';
import { DataValue } from '../components/DataValue';
import { useToast } from '../components/Toast';
import {
  Card,
  EmptyState,
  ErrorState,
  Field,
  InlineAlert,
  Pagination,
  Pill,
  Segmented,
  SkeletonRows,
} from '../components/ui';

/* ================================================================== */
/* Account class + backend extras                                      */
/* ================================================================== */

type AccountClass = 'player' | 'tester' | 'synthetic';

const ACCOUNT_CLASSES: AccountClass[] = ['player', 'tester', 'synthetic'];
const CLASS_LABEL: Record<AccountClass, string> = { player: 'Player', tester: 'Tester', synthetic: 'Synthetic' };
const CLASS_PLURAL: Record<AccountClass, string> = { player: 'Players', tester: 'Testers', synthetic: 'Synthetic' };

interface PlayerExtra {
  account_class: AccountClass | null;
  account_class_basis: string | null;
  map_name: string | null;
  active_task_name: string | null;
}

type PlayerRow = PlayerSummary & PlayerExtra;

type PlayerDetailRow = PlayerDetail & {
  account_class?: AccountClass | string | null;
  account_class_basis?: string | null;
  map_name?: string | null;
  active_task_name?: string | null;
};

function asRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
}

function strOrNull(value: unknown): string | null {
  return typeof value === 'string' && value.trim() !== '' ? value : null;
}

function isAccountClass(value: unknown): value is AccountClass {
  return value === 'player' || value === 'tester' || value === 'synthetic';
}

/** Only trusts account_class reported by the backend — never inferred from names. */
function readAccountClass(value: unknown): AccountClass | null {
  return isAccountClass(value) ? value : null;
}

function extraFromRaw(raw: unknown): PlayerExtra {
  const r = asRecord(raw);
  return {
    account_class: readAccountClass(r.account_class),
    account_class_basis: strOrNull(r.account_class_basis),
    map_name: strOrNull(r.map_name),
    active_task_name: strOrNull(r.active_task_name),
  };
}

/**
 * normalizePlayerList is the shared base normaliser; this wrapper additionally reads the
 * optional Phase II fields (account_class, account_class_basis, map_name, active_task_name)
 * straight from the payload so the UI does not depend on the shared normaliser keeping them.
 */
function normalizePlayerRows(raw: unknown): { total: number; players: PlayerRow[] } {
  const base = normalizePlayerList(raw);
  const obj = asRecord(raw);
  const rawList = Array.isArray(obj.players) ? obj.players : Array.isArray(raw) ? raw : [];
  const byAccount = new Map<string, unknown>();
  for (const entry of rawList) {
    const er = asRecord(entry);
    if (typeof er.account === 'string') byAccount.set(er.account, entry);
  }
  return {
    total: base.total,
    players: base.players.map((p) => ({ ...p, ...extraFromRaw(byAccount.get(p.account)) })),
  };
}

function normalizePlayerDetailExt(raw: unknown): PlayerDetailRow {
  const base = normalizePlayerDetail(raw);
  const r = asRecord(raw);
  return {
    ...base,
    account_class: readAccountClass(r.account_class),
    account_class_basis: strOrNull(r.account_class_basis),
    map_name: strOrNull(r.map_name),
    active_task_name: strOrNull(r.active_task_name),
  };
}

function classPillFor(accountClass: AccountClass | null, basis: string | null, synthetic: boolean): { label: string; cls: string; title: string } | null {
  if (accountClass) {
    return {
      label: CLASS_LABEL[accountClass],
      cls: `pl-class-${accountClass}`,
      title: `Account class reported by the backend${basis ? ` (basis: ${basis})` : ''}`,
    };
  }
  if (synthetic) {
    return { label: 'Synthetic', cls: 'pl-class-synthetic', title: 'Synthetic or derived test data reported by the backend' };
  }
  return null;
}

/* ================================================================== */
/* Catalog lookup for inventory, gems and character portraits          */
/* ================================================================== */

function useCatalogItems(ids: Id[]): Record<string, CatalogItem | null> {
  const unique = useMemo(() => {
    const seen = new Map<string, Id>();
    for (const id of ids) {
      const k = text(id);
      if (k && k !== '—' && !seen.has(k)) seen.set(k, id);
    }
    return seen;
  }, [ids]);
  const signature = useMemo(() => Array.from(unique.keys()).sort().join('|'), [unique]);
  const [map, setMap] = useState<Record<string, CatalogItem | null>>({});

  useEffect(() => {
    let cancelled = false;
    const keys = signature ? signature.split('|') : [];
    if (keys.length === 0) {
      setMap({});
      return;
    }
    Promise.all(
      keys.map(async (key) => {
        try {
          const raw = await api<unknown>(`/api/catalog/${encodeURIComponent(key)}`);
          return { key, item: normalizeCatalogItem(raw) };
        } catch {
          return { key, item: null };
        }
      }),
    ).then((results) => {
      if (cancelled) return;
      const out: Record<string, CatalogItem | null> = {};
      const found: CatalogItem[] = [];
      for (const r of results) {
        out[r.key] = r.item;
        if (r.item && r.item.name) found.push(r.item);
      }
      if (found.length > 0) rememberItems(found);
      setMap(out);
    });
    return () => {
      cancelled = true;
    };
  }, [signature]);

  return map;
}

/* ================================================================== */
/* List view                                                           */
/* ================================================================== */

type StatusFilter = 'all' | 'online' | 'offline';
type ClassFilter = 'all' | AccountClass;

interface PlayerListResult {
  total: number;
  players: PlayerRow[];
  aggregate: { scanned: number; total: number } | null;
  classesSeen: boolean;
}

const AGGREGATE_PAGE = 200;
const AGGREGATE_CAP = 2000;

export function PlayersPage({ route }: { route: Route }) {
  const account = route.path[0] ?? '';
  if (account) return <PlayerDetailView account={account} />;
  return <PlayerListView />;
}

function PlayerListView() {
  const [query, setQuery] = useState('');
  const debouncedQuery = useDebounced(query.trim(), 300);
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('all');
  const [classFilter, setClassFilter] = useState<ClassFilter>('all');
  const [offset, setOffset] = useState(0);
  const [limit, setLimit] = useState(25);

  useEffect(() => {
    setOffset(0);
  }, [debouncedQuery, statusFilter, classFilter]);

  const state = useAsync<PlayerListResult>(async (signal) => {
    const q = `q=${encodeURIComponent(debouncedQuery)}`;
    if (statusFilter === 'all' && classFilter === 'all') {
      const rows = normalizePlayerRows(
        await api<PlayerListResponse>(`/api/players?limit=${limit}&offset=${offset}&${q}`, { signal }),
      );
      return {
        total: rows.total,
        players: rows.players,
        aggregate: null,
        classesSeen: rows.players.some((p) => p.account_class !== null),
      };
    }
    // The list endpoint has no status or account-class filter, so filtering honestly means
    // scanning the matching result set in pages (bounded) and filtering client-side using
    // only the account_class values the backend reported.
    let off = 0;
    let all: PlayerRow[] = [];
    let total = 0;
    for (;;) {
      const rows = normalizePlayerRows(
        await api<PlayerListResponse>(`/api/players?limit=${AGGREGATE_PAGE}&offset=${off}&${q}`, { signal }),
      );
      total = rows.total;
      all = all.concat(rows.players);
      off += rows.players.length;
      if (rows.players.length === 0 || all.length >= total || off >= AGGREGATE_CAP) break;
    }
    const filtered = all.filter((p) => {
      if (statusFilter === 'online' && !p.online) return false;
      if (statusFilter === 'offline' && p.online) return false;
      if (classFilter !== 'all' && p.account_class !== classFilter) return false;
      return true;
    });
    return {
      total: filtered.length,
      players: filtered.slice(offset, offset + limit),
      aggregate: { scanned: all.length, total },
      classesSeen: all.some((p) => p.account_class !== null),
    };
  }, [debouncedQuery, statusFilter, classFilter, offset, limit]);

  const { data, error, loading, reload, loadedAt } = state;

  const onStatus = (next: StatusFilter) => {
    setStatusFilter(next);
    setOffset(0);
  };
  const onClass = (next: ClassFilter) => {
    setClassFilter(next);
    setOffset(0);
  };
  const onLimit = (next: number) => {
    setLimit(next);
    setOffset(0);
  };
  const clearAll = () => {
    setQuery('');
    setStatusFilter('all');
    setClassFilter('all');
  };

  const filtersActive = debouncedQuery !== '' || statusFilter !== 'all' || classFilter !== 'all';
  const showClassChips = Boolean(data?.classesSeen) || classFilter !== 'all';
  const aggregated = statusFilter !== 'all' || classFilter !== 'all';

  return (
    <div className="players-page pl-index">
      <header className="players-head">
        <div className="players-head-main">
          <div className="pl-eyebrow">World directory</div>
          <h1 className="players-title">Players</h1>
          <p className="players-sub">Casefiles from the world save directory — progression, roster and wallet at a glance. Open an account to inspect its dossier.</p>
        </div>
        <div className="players-head-actions">
          {loadedAt ? <span className="meta-stamp">Updated {fmtRelative(loadedAt)}</span> : null}
          <button type="button" className="btn btn-sm" onClick={() => reload(true)} disabled={loading}>
            <Icon name="refresh" size={15} />
            {loading && data ? 'Refreshing…' : 'Refresh'}
          </button>
        </div>
      </header>

      <Card flush className="pl-panel">
        <div className="pl-controls">
          <div className="pl-search-row">
            <label className="sr-only" htmlFor="players-search">
              Search players by account
            </label>
            <div className="search-input search-input-lg pl-search">
              <Icon name="search" size={16} />
              <input
                id="players-search"
                className="input"
                type="search"
                placeholder="Search by account name…"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                autoComplete="off"
                spellCheck={false}
              />
              {query ? (
                <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label="Clear player search">
                  <Icon name="close" size={13} />
                </button>
              ) : null}
            </div>
            <div className="pl-status" role="group" aria-label="Filter players by status">
              <span className="pl-filter-label">Status</span>
              <Segmented
                ariaLabel="Filter players by status"
                value={statusFilter}
                onChange={onStatus}
                options={[
                  { value: 'all', label: 'All' },
                  { value: 'online', label: 'Online' },
                  { value: 'offline', label: 'Offline' },
                ]}
              />
            </div>
            {data ? (
              <div className="pl-count">
                <span className="pl-count-value">{fmtNumber(data.total, true)}</span>
                <span className="pl-count-label">accounts</span>
              </div>
            ) : null}
          </div>

          {showClassChips ? (
            <div className="pl-chips" role="group" aria-label="Filter players by account class">
              <span className="pl-filter-label">Account class</span>
              <button
                type="button"
                className={cx('pl-chip', classFilter === 'all' && 'is-active')}
                aria-pressed={classFilter === 'all'}
                onClick={() => onClass('all')}
              >
                All accounts
              </button>
              {ACCOUNT_CLASSES.map((c) => (
                <button
                  key={c}
                  type="button"
                  className={cx('pl-chip', `pl-chip-${c}`, classFilter === c && 'is-active')}
                  aria-pressed={classFilter === c}
                  onClick={() => onClass(c)}
                  title={`Show accounts the backend classifies as ${c}`}
                >
                  <span className={cx('pl-chip-dot', `pl-class-${c}`)} aria-hidden="true" />
                  {CLASS_PLURAL[c]}
                </button>
              ))}
            </div>
          ) : null}

          {aggregated && data?.aggregate ? (
            <div className="pl-aggregate-note">
              <Icon name="info" size={14} />
              Filtered {fmtNumber(data.aggregate.scanned, true)} of {fmtNumber(data.aggregate.total, true)} matching accounts
              {data.aggregate.total > data.aggregate.scanned ? ' (bounded scan — narrow the search for complete coverage)' : ''}.
            </div>
          ) : null}
        </div>

        {error && !data ? (
          <div className="pad">
            <ErrorState error={error} onRetry={() => reload(false)} title="Could not load players" />
          </div>
        ) : loading && !data ? (
          <div className="pad">
            <SkeletonRows rows={8} />
          </div>
        ) : data && data.players.length === 0 ? (
          <div className="pad">
            <EmptyState
              icon="users"
              title={
                debouncedQuery
                  ? `No players match “${debouncedQuery}”`
                  : filtersActive
                    ? 'No accounts match these filters'
                    : 'No player saves found'
              }
              hint={
                debouncedQuery
                  ? 'Account names are matched by the server. Try a shorter fragment or clear the search.'
                  : filtersActive
                    ? 'Switch the filters back to All to see every account.'
                    : 'Blueprint reads accounts from the world save directory. Once saves exist they will appear here.'
              }
              action={
                filtersActive ? (
                  <button type="button" className="btn btn-sm" onClick={clearAll}>
                    Clear filters
                  </button>
                ) : undefined
              }
            />
          </div>
        ) : data ? (
          <>
            {error ? (
              <div className="pad-x">
                <InlineAlert tone="warn" compact>
                  Refresh failed: {error.message}
                </InlineAlert>
              </div>
            ) : null}
            <div className="table-wrap pl-table-wrap">
              <table className="table table-hover players-table">
                <thead>
                  <tr>
                    <th scope="col">Account</th>
                    <th scope="col">Status</th>
                    <th scope="col" className="num">Level</th>
                    <th scope="col" className="num">World level</th>
                    <th scope="col" className="num">Team EXP</th>
                    <th scope="col">Map</th>
                    <th scope="col">Current task</th>
                    <th scope="col" className="num">Roster</th>
                    <th scope="col" className="num">Completed</th>
                    <th scope="col">Modified</th>
                  </tr>
                </thead>
                <tbody>
                  {data.players.map((p) => {
                    const classPill = classPillFor(p.account_class, p.account_class_basis, p.synthetic);
                    const href = routeHref(`players/${encodePath(p.account)}`);
                    return (
                      <tr key={p.account}>
                        <td>
                          <span className="pl-id">
                            <a className="pl-avatar" href={href} tabIndex={-1} aria-hidden="true">
                              {initials(p.account)}
                            </a>
                            <span className="pl-id-text">
                              <a className="row-link pl-account" href={href}>
                                {p.account}
                              </a>
                              <span className="pl-id-sub">
                                {classPill ? (
                                  <span className={cx('pl-class', classPill.cls)} title={classPill.title}>
                                    {classPill.label}
                                  </span>
                                ) : null}
                                <span className="mono">UID {p.uid !== null ? text(p.uid) : '—'}</span>
                              </span>
                            </span>
                          </span>
                        </td>
                        <td>
                          <Pill tone={p.online ? 'ok' : 'muted'} dot>
                            {p.online ? 'Online' : 'Offline'}
                          </Pill>
                        </td>
                        <td className="num mono">{fmtNumber(p.level, true)}</td>
                        <td className="num mono">{fmtNumber(p.world_level, true)}</td>
                        <td className="num mono pl-quiet">{fmtNumber(p.team_exp, true)}</td>
                        <td>
                          {p.map_name ? (
                            <span className="pl-two-line">
                              <span className="pl-primary">{p.map_name}</span>
                              <span className="pl-secondary mono">{p.map_id !== null ? `#${text(p.map_id)}` : 'map'}</span>
                            </span>
                          ) : (
                            <span className="mono pl-raw">{p.map_id !== null ? text(p.map_id) : '—'}</span>
                          )}
                        </td>
                        <td>
                          {p.current_task ? (
                            <span className="pl-two-line">
                              {p.active_task_name ? <span className="pl-primary">{p.active_task_name}</span> : null}
                              <span className={cx('task-chip', !p.active_task_name && 'mono')}>
                                {p.active_task_name ? `T${text(p.current_task.task_id)} / S${text(p.current_task.step_id)}` : (
                                  <>
                                    T{text(p.current_task.task_id)} <span className="sep">/</span> S{text(p.current_task.step_id)}
                                  </>
                                )}
                              </span>
                            </span>
                          ) : (
                            <span className="dv-empty">—</span>
                          )}
                        </td>
                        <td className="num mono">{fmtNumber(p.roster_count, true)}</td>
                        <td className="num mono">{fmtNumber(p.completed_tasks, true)}</td>
                        <td className="nowrap pl-modified" title={p.modified_ms ? fmtDateTime(p.modified_ms) : undefined}>
                          {p.modified_ms ? fmtRelative(p.modified_ms) : '—'}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
            <Pagination offset={offset} limit={limit} total={data.total} onOffset={setOffset} onLimit={onLimit} busy={loading} />
          </>
        ) : null}
      </Card>
    </div>
  );
}

/* ================================================================== */
/* Detail view                                                         */
/* ================================================================== */

type DossierTab = 'overview' | 'roster' | 'inventory' | 'mail' | 'technical';

function PlayerDetailView({ account }: { account: string }) {
  const { user } = useSession();
  const staff = isStaffRole(user.role);
  const { data, error, loading, reload, loadedAt } = useAsync<PlayerDetailRow>(
    (signal) => api<PlayerDetail>(`/api/players/${encodeURIComponent(account)}`, { signal }).then(normalizePlayerDetailExt),
    [account],
  );
  const servicesState = useAsync<ServiceStatus[]>(
    (signal) => api<unknown>('/api/services', { signal }).then(normalizeServices),
    [],
  );

  const gateway = useMemo(() => deriveGateway(servicesState.data), [servicesState.data]);
  const gatewayUnknown = servicesState.error !== null || (servicesState.data !== null && !gateway.known);

  const inventory = useMemo(() => data?.inventory ?? [], [data]);
  const gemItemIds = useMemo<Id[]>(() => {
    if (!data) return [];
    const ids: Id[] = [];
    for (const slot of normalizeTeam(data.team)) {
      for (const member of slot.members) for (const gem of member.gems) ids.push(gem.item_id);
    }
    for (const gem of data.reactor?.gems ?? []) ids.push(gem.item_id);
    return ids;
  }, [data]);
  const characterIds = useMemo<Id[]>(() => {
    if (!data) return [];
    const ids: Id[] = [];
    for (const c of data.characters ?? []) ids.push(c.character_id);
    for (const r of data.roster ?? []) ids.push(r);
    for (const slot of normalizeTeam(data.team)) for (const m of slot.members) ids.push(m.character_id);
    return ids;
  }, [data]);
  const allItemIds = useMemo<Id[]>(() => [...inventory.map((i) => i.item_id), ...gemItemIds, ...characterIds], [inventory, gemItemIds, characterIds]);
  const catalog = useCatalogItems(allItemIds);

  const [tab, setTab] = useState<DossierTab>('overview');
  const [invQuery, setInvQuery] = useState('');
  const [invView, setInvView] = useState<'grid' | 'list'>('grid');
  useEffect(() => {
    setTab('overview');
    setInvQuery('');
  }, [account]);
  const tabRefs = useRef<Record<string, HTMLButtonElement | null>>({});

  const refresh = () => {
    reload(true);
    servicesState.reload(true);
  };

  if (loading && !data) {
    return (
      <div className="players-page players-dossier-page">
        <header className="dossier-head dossier-head-loading">
          <div className="dossier-head-main">
            <a className="dossier-back" href={routeHref('players')}>
              <Icon name="arrowLeft" size={14} /> All players
            </a>
            <h1 className="dossier-title dossier-title-inline">{account}</h1>
          </div>
        </header>
        <div className="card">
          <SkeletonRows rows={10} />
        </div>
      </div>
    );
  }

  if (!data) {
    const notFound = error?.status === 404;
    return (
      <div className="players-page players-dossier-page">
        <header className="dossier-head dossier-head-loading">
          <div className="dossier-head-main">
            <a className="dossier-back" href={routeHref('players')}>
              <Icon name="arrowLeft" size={14} /> All players
            </a>
            <h1 className="dossier-title dossier-title-inline">{account}</h1>
          </div>
        </header>
        {notFound ? (
          <div className="card">
            <EmptyState
              icon="user"
              title={`No save found for “${account}”`}
              hint="The account does not exist in the world save directory, or its files are absent."
              action={
                <a className="btn btn-primary" href={routeHref('players')}>
                  Back to players
                </a>
              }
            />
          </div>
        ) : (
          <ErrorState error={error} onRetry={() => reload(false)} title={`Could not load ${account}`} />
        )}
      </div>
    );
  }

  const team = normalizeTeam(data.team);
  const quests = data.quests;
  const reactorGems = data.reactor?.gems ?? [];
  const characters = data.characters ?? [];
  const roster = data.roster ?? [];
  const wallet = data.wallet ?? [];
  const mail = data.mail;
  const files = data.files ?? [];
  const mapName = strOrNull(data.map_name);
  const taskName = strOrNull(data.active_task_name);
  const detailClass = isAccountClass(data.account_class) ? data.account_class : null;
  const classBasis = strOrNull(data.account_class_basis);

  const primaryCharId: Id | null = roster.length > 0 ? roster[0] : characters.length > 0 ? characters[0].character_id : null;
  const primaryChar = primaryCharId !== null ? catalog[itemKey(primaryCharId)] ?? null : null;
  const primaryCharName = primaryChar?.name || (primaryCharId !== null ? `Character ${text(primaryCharId)}` : null);

  const inventoryTotal = inventory.reduce((sum, i) => sum + (i.count || 0), 0);
  const bagRows = inventory.map((inv, i) => {
    const info = catalog[itemKey(inv.item_id)] ?? null;
    const label = inv.name || info?.name || fallbackItemLabel(inv.item_id);
    const category = inv.category || info?.category || null;
    const rarity = info?.rarity ?? null;
    return { inv, i, label, category, rarity, icon_url: info?.icon_url ?? null };
  });
  const invFilter = invQuery.trim().toLowerCase();
  const filteredBag = invFilter
    ? bagRows.filter(({ label, category, inv }) =>
        label.toLowerCase().includes(invFilter) ||
        (category ?? '').toLowerCase().includes(invFilter) ||
        text(inv.item_id).toLowerCase().includes(invFilter),
      )
    : bagRows;

  const tabs: { id: DossierTab; label: string; countLabel?: string; icon: 'file' | 'users' | 'package' | 'mail' | 'terminal' }[] = [
    { id: 'overview', label: 'Overview', icon: 'file' },
    { id: 'roster', label: 'Roster & Team', countLabel: `${fmtNumber(characters.length, true)} owned`, icon: 'users' },
    { id: 'inventory', label: 'Inventory', countLabel: `${fmtNumber(inventory.length, true)} stacks`, icon: 'package' },
    { id: 'mail', label: 'Mail & Progress', icon: 'mail' },
    { id: 'technical', label: 'Technical', icon: 'terminal' },
  ];

  const mapLabel = mapName || (data.map_id !== null ? `#${text(data.map_id)}` : '—');

  return (
    <div className="players-page players-dossier-page">
      <header className="dossier-head">
        <div className="dossier-head-main">
          <a className="dossier-back" href={routeHref('players')}>
            <Icon name="arrowLeft" size={14} /> All players
          </a>
          <div className="dossier-crumb">
            <span className="dossier-crumb-label">Account casefile</span>
            <span className="dossier-crumb-rule" aria-hidden="true" />
            <span className="dossier-crumb-meta">
              UID <span className="mono">{data.uid !== null ? text(data.uid) : '—'}</span>
            </span>
            {loadedAt ? <span className="dossier-crumb-meta">Loaded {fmtRelative(loadedAt)}</span> : null}
          </div>
        </div>
        <div className="dossier-head-actions">
          <button type="button" className="btn btn-sm btn-ghost" onClick={refresh} disabled={loading}>
            <Icon name="refresh" size={15} />
            {loading ? 'Refreshing…' : 'Refresh'}
          </button>
          <a className="btn btn-sm" href={routeHref(`quests?account=${encodeURIComponent(account)}`)}>
            <Icon name="map" size={15} />
            Inspect quest
          </a>
          {staff ? (
            <a className="btn btn-sm btn-primary" href={routeHref(`sparrow?to=${encodeURIComponent(account)}`)}>
              <Icon name="send" size={15} />
              Send via Sparrow Post
            </a>
          ) : null}
        </div>
      </header>

      {error ? (
        <div className="stack-sm">
          <InlineAlert tone="warn" compact>
            Refresh failed — showing the last successful snapshot: {error.message}
          </InlineAlert>
        </div>
      ) : null}

      <section className="dossier-file" aria-label="Account summary">
        <div className="dossier-file-main">
          <div className={cx('dossier-portrait', `rarity-${rarityTone(primaryChar?.rarity ?? null)}`, primaryCharId === null && 'is-fallback')}>
            {primaryCharId !== null ? (
              <>
                <ItemIcon
                  item={{
                    id: primaryCharId,
                    name: primaryCharName,
                    category: 'characters',
                    rarity: primaryChar?.rarity ?? null,
                    icon_url: primaryChar?.icon_url ?? null,
                  }}
                  size="xl"
                  portrait
                  className="dossier-portrait-icon"
                />
                {primaryCharName ? (
                  <span className="dossier-portrait-caption" title={`Lead character portrait: ${primaryCharName}`}>
                    <span className="dossier-portrait-role">Lead character</span>
                    <span className="dossier-portrait-name">{primaryCharName}</span>
                  </span>
                ) : null}
              </>
            ) : (
              <>
                <span className="dossier-emblem" aria-hidden="true">
                  <BrandEmblem size={52} />
                  <span className="dossier-emblem-initials">{initials(data.account)}</span>
                </span>
                <span className="dossier-portrait-caption" title="No character portrait available — account emblem shown">
                  <span className="dossier-portrait-role">No character</span>
                  <span className="dossier-portrait-name">{data.account}</span>
                </span>
              </>
            )}
          </div>

          <div className="dossier-identity">
            <div className="dossier-title-row">
              <h1 className="dossier-title">{data.account}</h1>
              <div className="pill-row">
                <Pill tone={data.online ? 'ok' : 'muted'} dot>
                  {data.online ? 'Online' : 'Offline'}
                </Pill>
              </div>
            </div>

            <div className="dossier-idrow">
              <div className="dossier-idcell">
                <span className="mini-label">Lead character</span>
                <span className="dossier-idvalue">{primaryCharName ?? 'No character recorded'}</span>
              </div>
              <div className="dossier-idcell">
                <span className="mini-label">Character ID</span>
                <span className="dossier-idvalue mono">{primaryCharId !== null ? `#${text(primaryCharId)}` : '—'}</span>
              </div>
              <div className="dossier-idcell">
                <span className="mini-label">Account class</span>
                <span className="dossier-idvalue">
                  {detailClass ? (
                    <>
                      <span className={cx('pl-class', `pl-class-${detailClass}`)}>{CLASS_LABEL[detailClass]}</span>
                      <span className="dossier-basis">
                        {classBasis ? (
                          <>
                            basis <span className="mono">{classBasis}</span>
                          </>
                        ) : (
                          'reported by backend'
                        )}
                      </span>
                    </>
                  ) : (
                    <span className="dv-empty">Not reported by the backend</span>
                  )}
                </span>
              </div>
            </div>

            {taskName || quests?.main ? (
              <div className="dossier-now">
                <span className="dossier-now-label">Active task</span>
                <span className="dossier-now-value">{taskName || `Task #${quests?.main ? text(quests.main.task_id) : '—'}`}</span>
                {quests?.main ? (
                  <span className="dossier-now-meta mono">
                    T{text(quests.main.task_id)} / S{quests.main.step_id !== null ? text(quests.main.step_id) : '—'}
                    {quests.main.step_idx !== null ? ` · step ${fmtNumber(quests.main.step_idx, true)}` : ''}
                  </span>
                ) : null}
              </div>
            ) : null}
          </div>
        </div>

        <div className="dossier-instruments">
          <Vital label="Level" value={fmtNumber(data.level, true)} />
          <Vital label="World level" value={fmtNumber(data.world_level, true)} />
          <Vital label="Team EXP" value={fmtNumber(data.team_exp, true)} />
          <Vital label="Stamina" value={fmtNumber(data.stamina, true)} />
          <Vital
            label="Map"
            value={mapLabel}
            mono={!mapName}
            text={Boolean(mapName)}
            sub={mapName && data.map_id !== null ? `#${text(data.map_id)}` : undefined}
          />
          <Vital label="Active roster" value={fmtNumber(roster.length, true)} />
          <Vital label="Completed tasks" value={fmtNumber(quests?.completed_count, true)} />
          <Vital label="Inventory stacks" value={fmtNumber(inventory.length, true)} />
        </div>
      </section>

      <nav className="dossier-tabs" role="tablist" aria-label="Dossier sections">
        {tabs.map((t) => (
          <button
            key={t.id}
            ref={(el) => {
              tabRefs.current[t.id] = el;
            }}
            type="button"
            role="tab"
            id={`dossier-tab-${t.id}`}
            aria-selected={tab === t.id}
            aria-controls={`dossier-panel-${t.id}`}
            tabIndex={tab === t.id ? 0 : -1}
            className={cx('dossier-tab', tab === t.id && 'is-active')}
            onClick={() => setTab(t.id)}
            onKeyDown={(e) => {
              if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft' && e.key !== 'Home' && e.key !== 'End') return;
              e.preventDefault();
              const idx = tabs.findIndex((x) => x.id === tab);
              let nextIdx = idx;
              if (e.key === 'ArrowRight') nextIdx = (idx + 1) % tabs.length;
              else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + tabs.length) % tabs.length;
              else if (e.key === 'Home') nextIdx = 0;
              else nextIdx = tabs.length - 1;
              const next = tabs[nextIdx];
              setTab(next.id);
              tabRefs.current[next.id]?.focus();
            }}
          >
            <Icon name={t.icon} size={15} />
            <span className="dossier-tab-label">{t.label}</span>
            {t.countLabel ? <span className="dossier-tab-count">{t.countLabel}</span> : null}
          </button>
        ))}
      </nav>

      <div
        className="dossier-panel"
        role="tabpanel"
        id={`dossier-panel-${tab}`}
        aria-labelledby={`dossier-tab-${tab}`}
        tabIndex={0}
      >
        {tab === 'overview' ? (
          <div className="stack-lg">
            <div className="dossier-cols">
              <div className="dossier-col">
                <Section
                  title="Current quest"
                  sub="Main task recorded on this save. Named titles appear when the backend maps them; raw IDs stay available as technical references."
                  actions={quests?.main ? <Pill tone="gold" mono>Task {text(quests.main.task_id)}</Pill> : null}
                >
                  {!quests ? (
                    <EmptyState compact icon="map" title="No quest state recorded" hint="This save has no readable quest progress block." />
                  ) : (
                    <div className="stack">
                      <div className="quest-main-grid">
                        <div className="quest-main-cell">
                          <span className="mini-label">Main task</span>
                          <span className="quest-main-value">{quests.main ? taskName || `Task #${text(quests.main.task_id)}` : '—'}</span>
                        </div>
                        <div className="quest-main-cell">
                          <span className="mini-label">Step index</span>
                          <span className="quest-main-value mono">{quests.main ? fmtNumber(quests.main.step_idx, true) : '—'}</span>
                        </div>
                        <div className="quest-main-cell">
                          <span className="mini-label">Step ID</span>
                          <span className="quest-main-value mono">{quests.main && quests.main.step_id !== null ? text(quests.main.step_id) : '—'}</span>
                        </div>
                        <div className="quest-main-cell">
                          <span className="mini-label">Progress count</span>
                          <span className="quest-main-value mono">{quests.main ? fmtNumber(quests.main.progress_count, true) : '—'}</span>
                        </div>
                      </div>
                      <div className="dossier-inline-links">
                        <button type="button" className="link-btn" onClick={() => setTab('mail')}>
                          Open quest &amp; mail details <Icon name="arrowRight" size={13} />
                        </button>
                        <a className="link-btn" href={routeHref(`quests?account=${encodeURIComponent(account)}`)}>
                          <Icon name="map" size={13} /> Inspect quest
                        </a>
                      </div>
                    </div>
                  )}
                </Section>
              </div>

              <div className="dossier-col">
                <Section
                  title="Wallet"
                  sub="Currency balances stored on this save."
                  actions={<span className="meta-stamp">{wallet.length} {wallet.length === 1 ? 'currency' : 'currencies'}</span>}
                >
                  {wallet.length === 0 ? (
                    <EmptyState compact icon="coins" title="No wallet entries" hint={data.wallet === null ? 'The save did not expose a wallet block.' : 'No currency balances are stored on this save.'} />
                  ) : (
                    <ul className="wallet-grid">
                      {wallet.map((w, i) => (
                        <li key={`${text(w.money_type)}-${i}`} className="wallet-tile">
                          <span className="wallet-tile-icon" aria-hidden="true">
                            <Icon name="coins" size={16} />
                          </span>
                          <span className="wallet-tile-main">
                            <span className="wallet-tile-label">Money type</span>
                            <span className="wallet-tile-type mono" title="Money type ID">
                              Type {text(w.money_type)}
                            </span>
                          </span>
                          <span className="wallet-tile-amount">{fmtNumber(w.amount, true)}</span>
                        </li>
                      ))}
                    </ul>
                  )}
                </Section>
              </div>
            </div>

            <DeveloperActionsSection
              player={data}
              gateway={gateway}
              gatewayUnknown={gatewayUnknown}
              onDone={() => {
                reload(true);
                servicesState.reload(true);
              }}
            />
          </div>
        ) : null}

        {tab === 'roster' ? (
          <div className="stack-lg">
            <Section
              title="Characters"
              sub="Owned characters on this save. Portraits resolve from the local catalog asset mapping; missing assets keep an explicit emblem."
              actions={<span className="meta-stamp">{characters.length} owned · {roster.length} in active roster</span>}
            >
              {characters.length === 0 ? (
                <EmptyState compact icon="users" title="No characters recorded" hint="The save contains no character entries." />
              ) : (
                <div className="roster-grid">
                  {characters.map((c, i) => {
                    const info = catalog[itemKey(c.character_id)] ?? null;
                    const label = info?.name || `Character ${text(c.character_id)}`;
                    const rarity = info?.rarity ?? null;
                    return (
                      <article className="roster-card" key={`${text(c.inst_id)}-${i}`}>
                        <div className={cx('roster-art', `rarity-${rarityTone(rarity)}`)}>
                          <ItemIcon
                            item={{
                              id: c.character_id,
                              name: label,
                              category: 'characters',
                              rarity,
                              icon_url: info?.icon_url ?? null,
                            }}
                            size="lg"
                            portrait
                            className="roster-art-icon"
                          />
                          <span className="roster-level">Lv {fmtNumber(c.level, true)}</span>
                        </div>
                        <div className="roster-body">
                          <span className="roster-name" title={label}>
                            {label}
                          </span>
                          <span className="roster-ids">
                            <span className="mono" title="Character ID">#{text(c.character_id)}</span>
                            <span className="mono" title="Instance ID">inst #{text(c.inst_id)}</span>
                          </span>
                          <div className="roster-facts">
                            <span>
                              <span className="mini-label">Break level</span>
                              <span className="mono">{fmtNumber(c.break_level, true)}</span>
                            </span>
                            <span>
                              <span className="mini-label">Motive stone</span>
                              <span className="mono">{c.motive_uniq_id !== null ? text(c.motive_uniq_id) : '—'}</span>
                            </span>
                          </div>
                        </div>
                      </article>
                    );
                  })}
                </div>
              )}
            </Section>

            <Section title="Roster" sub="Character IDs currently assigned to the active roster — a subset of the owned characters above.">
              {roster.length === 0 ? (
                <p className="muted-text">Roster is empty.</p>
              ) : (
                <div className="chip-row">
                  {roster.map((r, i) => {
                    const info = catalog[itemKey(r)] ?? null;
                    return (
                      <span className="chip roster-chip" key={`${text(r)}-${i}`} title={`Character #${text(r)}`}>
                        <ItemIcon
                          item={{ id: r, name: info?.name || `Character ${text(r)}`, category: 'characters', rarity: info?.rarity ?? null, icon_url: info?.icon_url ?? null }}
                          size="xs"
                          className="roster-chip-icon"
                        />
                        <span className="roster-chip-name">{info?.name || `#${text(r)}`}</span>
                        <span className="mono muted-text small">#{text(r)}</span>
                      </span>
                    );
                  })}
                </div>
              )}
            </Section>

            <Section
              title="Team & reactor gems"
              sub="Squad slots, socketed gems and reactor gems read from the save."
            >
              {team.length === 0 && reactorGems.length === 0 ? (
                <EmptyState compact icon="diamond" title="No team or reactor data" hint="This save does not expose team slots or reactor gems." />
              ) : (
                <div className="stack">
                  {team.length > 0 ? (
                    <div className="team-grid">
                      {team.map((slot, i) => (
                        <div className="team-slot" key={`${text(slot.slot)}-${i}`}>
                          <div className="team-slot-head">
                            <span className="mini-label">Team slot</span>
                            <span className="team-slot-id mono">{text(slot.slot)}</span>
                          </div>
                          {slot.members.length === 0 ? (
                            <p className="muted-text">No members in this slot.</p>
                          ) : (
                            slot.members.map((m, mi) => {
                              const info = catalog[itemKey(m.character_id)] ?? null;
                              const label = info?.name || `Character ${text(m.character_id)}`;
                              return (
                                <div className="team-member" key={`${text(m.inst_id)}-${mi}`}>
                                  <div className="team-member-head">
                                    <span className="team-member-id">
                                      <ItemIcon
                                        item={{ id: m.character_id, name: label, category: 'characters', rarity: info?.rarity ?? null, icon_url: info?.icon_url ?? null }}
                                        size="xs"
                                      />
                                      <span className="team-member-name">{label}</span>
                                    </span>
                                    <span className="mono muted-text" title="Instance ID">inst #{text(m.inst_id)}</span>
                                  </div>
                                  {m.gems.length === 0 ? (
                                    <span className="muted-text small">No gems socketed.</span>
                                  ) : (
                                    <div className="chip-row">
                                      {m.gems.map((g, gi) => (
                                        <span className="gem-chip" key={gi} title={`Item #${text(g.item_id)} · State: ${text(g.state) || '—'}`}>
                                          <span className="gem-slot mono">S{text(g.slot)}</span>
                                          <span className="gem-name">{gemLabel(g.item_id, catalog)}</span>
                                        </span>
                                      ))}
                                    </div>
                                  )}
                                </div>
                              );
                            })
                          )}
                        </div>
                      ))}
                    </div>
                  ) : null}

                  {reactorGems.length > 0 ? (
                    <div>
                      <h3 className="dossier-sub-title">Reactor gems</h3>
                      <div className="table-wrap">
                        <table className="table table-compact">
                          <thead>
                            <tr>
                              <th scope="col">Instance</th>
                              <th scope="col" className="num">Slot</th>
                              <th scope="col">Gem</th>
                              <th scope="col">State</th>
                            </tr>
                          </thead>
                          <tbody>
                            {reactorGems.map((g, i) => (
                              <tr key={`${text(g.inst_id)}-${i}`}>
                                <td className="mono">#{text(g.inst_id)}</td>
                                <td className="num mono">{text(g.slot)}</td>
                                <td>
                                  {gemLabel(g.item_id, catalog)} <span className="mono muted-text small">#{text(g.item_id)}</span>
                                </td>
                                <td>
                                  <DataValue value={g.state} />
                                </td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    </div>
                  ) : null}
                </div>
              )}
            </Section>
          </div>
        ) : null}

        {tab === 'inventory' ? (
          <Section
            title="Bag"
            sub="Item stacks stored on this save. Names, rarity and icons resolve from the catalog when mapped; unmapped stacks keep an explicit fallback."
            actions={<span className="meta-stamp">{fmtNumber(inventoryTotal, true)} units across {fmtNumber(inventory.length, true)} stacks</span>}
          >
            {inventory.length === 0 ? (
              <EmptyState compact icon="package" title="Inventory is empty" hint={data.inventory === null ? 'The save did not expose an inventory block.' : 'No item stacks are stored on this save.'} />
            ) : (
              <div className="stack">
                <div className="inv-toolbar">
                  <div className="search-input inv-search">
                    <Icon name="search" size={15} />
                    <input
                      className="input"
                      type="search"
                      placeholder="Filter stacks by name, category or item ID…"
                      value={invQuery}
                      onChange={(e) => setInvQuery(e.target.value)}
                      aria-label="Filter inventory stacks"
                      autoComplete="off"
                      spellCheck={false}
                    />
                    {invQuery ? (
                      <button type="button" className="search-clear" onClick={() => setInvQuery('')} aria-label="Clear inventory filter">
                        <Icon name="close" size={13} />
                      </button>
                    ) : null}
                  </div>
                  <div className="inv-view">
                    <Segmented
                      ariaLabel="Inventory view"
                      value={invView}
                      onChange={setInvView}
                      options={[
                        { value: 'grid', label: 'Grid', icon: 'grid' },
                        { value: 'list', label: 'List', icon: 'list' },
                      ]}
                    />
                  </div>
                  <span className="inv-count meta-stamp">
                    {fmtNumber(filteredBag.length, true)} of {fmtNumber(bagRows.length, true)} stacks
                  </span>
                </div>

                {filteredBag.length === 0 ? (
                  <EmptyState
                    compact
                    icon="package"
                    title="No stacks match this filter"
                    hint={`No inventory stack matches “${invQuery.trim()}”. Clear the filter to see every stack.`}
                    action={
                      <button type="button" className="btn btn-sm" onClick={() => setInvQuery('')}>
                        Clear filter
                      </button>
                    }
                  />
                ) : invView === 'grid' ? (
                  <ul className="bag-grid">
                    {filteredBag.map(({ inv, i, label, category, rarity, icon_url }) => (
                      <li key={`${text(inv.item_id)}-${i}`} className={cx('bag-cell', `rarity-${rarityTone(rarity)}`)}>
                        <a
                          className="bag-link"
                          href={routeHref(`catalog/item/${encodePath(text(inv.item_id))}`)}
                          title={`Open ${label} in the Game Catalog`}
                        >
                          <span className={cx('bag-art', `rarity-${rarityTone(rarity)}`)}>
                            <ItemIcon
                              item={{ id: inv.item_id, name: label, category, rarity, icon_url }}
                              size="md"
                              className="bag-art-icon"
                            />
                            <span className="bag-qty mono">×{fmtNumber(inv.count, true)}</span>
                          </span>
                          <span className="bag-name">{label}</span>
                          <span className="bag-meta">
                            <span className="bag-cat">{category || 'Uncategorized'}</span>
                            <span className="mono bag-id">#{text(inv.item_id)}</span>
                          </span>
                          {rarity !== null ? (
                            <span className={cx('bag-rarity', `rarity-${rarityTone(rarity)}`)}>
                              <span className="rarity-diamond" aria-hidden="true" />
                              {rarityLabel(rarity)}
                            </span>
                          ) : null}
                        </a>
                      </li>
                    ))}
                  </ul>
                ) : (
                  <ul className="inv-list">
                    {filteredBag.map(({ inv, i, label, category, rarity, icon_url }) => (
                      <li key={`${text(inv.item_id)}-${i}`}>
                        <a
                          className="inv-row"
                          href={routeHref(`catalog/item/${encodePath(text(inv.item_id))}`)}
                          title={`Open ${label} in the Game Catalog`}
                        >
                          <span className={cx('inv-row-art', `rarity-${rarityTone(rarity)}`)}>
                            <ItemIcon item={{ id: inv.item_id, name: label, category, rarity, icon_url }} size="sm" />
                          </span>
                          <span className="inv-row-main">
                            <span className="inv-row-name">{label}</span>
                            <span className="inv-row-meta">
                              <span>{category || 'Uncategorized'}</span>
                              <span className="mono">#{text(inv.item_id)}</span>
                            </span>
                          </span>
                          {rarity !== null ? (
                            <span className={cx('bag-rarity', `rarity-${rarityTone(rarity)}`)}>
                              <span className="rarity-diamond" aria-hidden="true" />
                              {rarityLabel(rarity)}
                            </span>
                          ) : null}
                          <span className="inv-row-qty mono">×{fmtNumber(inv.count, true)}</span>
                        </a>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </Section>
        ) : null}

        {tab === 'mail' ? (
          <div className="stack-lg">
            <Section
              title="Quest state"
              sub="Main task, active side tasks and accepted/tracked task lists."
              actions={quests?.main ? <Pill tone="gold" mono>Task {text(quests.main.task_id)}</Pill> : null}
            >
              {!quests ? (
                <EmptyState compact icon="map" title="No quest state recorded" hint="This save has no readable quest progress block." />
              ) : (
                <div className="stack">
                  <div className="quest-main-grid">
                    <div className="quest-main-cell">
                      <span className="mini-label">Main task</span>
                      <span className="quest-main-value">{quests.main ? taskName || `Task #${text(quests.main.task_id)}` : '—'}</span>
                    </div>
                    <div className="quest-main-cell">
                      <span className="mini-label">Step index</span>
                      <span className="quest-main-value mono">{quests.main ? fmtNumber(quests.main.step_idx, true) : '—'}</span>
                    </div>
                    <div className="quest-main-cell">
                      <span className="mini-label">Step ID</span>
                      <span className="quest-main-value mono">{quests.main && quests.main.step_id !== null ? text(quests.main.step_id) : '—'}</span>
                    </div>
                    <div className="quest-main-cell">
                      <span className="mini-label">Progress count</span>
                      <span className="quest-main-value mono">{quests.main ? fmtNumber(quests.main.progress_count, true) : '—'}</span>
                    </div>
                  </div>

                  <div>
                    <h3 className="dossier-sub-title">Active side tasks</h3>
                    {quests.side_tasks_active.length === 0 ? (
                      <p className="muted-text">No active side tasks.</p>
                    ) : (
                      <div className="table-wrap">
                        <table className="table table-compact">
                          <thead>
                            <tr>
                              <th scope="col">Task</th>
                              <th scope="col">Step</th>
                              <th scope="col" className="num">Step index</th>
                            </tr>
                          </thead>
                          <tbody>
                            {quests.side_tasks_active.map((t, i) => (
                              <tr key={`${text(t.task_id)}-${i}`}>
                                <td className="mono">#{text(t.task_id)}</td>
                                <td className="mono">{t.step_id !== null ? text(t.step_id) : '—'}</td>
                                <td className="num mono">{fmtNumber(t.step_idx, true)}</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    )}
                  </div>

                  <div className="grid grid-2">
                    <div className="panel-inset">
                      <span className="mini-label">Accepted tasks</span>
                      <DataValue value={quests.accepted_tasks} empty="None recorded" />
                    </div>
                    <div className="panel-inset">
                      <span className="mini-label">Tracked tasks</span>
                      <DataValue value={quests.tracked_tasks} empty="None recorded" />
                    </div>
                  </div>
                </div>
              )}
            </Section>

            <Section
              title="Mailbox"
              sub="Admin mail delivered to this account and mailbox claim state."
              actions={mail ? <Pill tone="muted" mono>{mail.admin_mails.length} admin mails</Pill> : null}
            >
              {!mail ? (
                <EmptyState compact icon="mail" title="No mail state" hint="The save did not expose mailbox claim data." />
              ) : (
                <div className="stack-sm">
                  <div className="mail-counts">
                    <div className="mail-count">
                      <span className="mail-count-icon" aria-hidden="true">
                        <Icon name="check" size={15} />
                      </span>
                      <span className="mail-count-body">
                        <span className="mini-label">Claimed IDs</span>
                        <span className="mail-count-value mono">{fmtNumber(mail.claimed_ids.length, true)}</span>
                      </span>
                    </div>
                    <div className="mail-count">
                      <span className="mail-count-icon" aria-hidden="true">
                        <Icon name="trash" size={15} />
                      </span>
                      <span className="mail-count-body">
                        <span className="mini-label">Deleted IDs</span>
                        <span className="mail-count-value mono">{fmtNumber(mail.deleted_ids.length, true)}</span>
                      </span>
                    </div>
                  </div>
                  {mail.admin_mails.length === 0 ? (
                    <p className="muted-text">No admin mail has been delivered to this account yet.</p>
                  ) : (
                    <div className="table-wrap">
                      <table className="table table-compact">
                        <thead>
                          <tr>
                            <th scope="col">Mail</th>
                            <th scope="col">Subject</th>
                            <th scope="col">Claimed</th>
                            <th scope="col">Delivered</th>
                          </tr>
                        </thead>
                        <tbody>
                          {mail.admin_mails.map((m, i) => (
                            <tr key={`${text(m.mail_id)}-${i}`}>
                              <td className="mono">#{text(m.mail_id)}</td>
                              <td>{m.subject || '—'}</td>
                              <td>
                                <Pill tone={m.claimed ? 'ok' : 'muted'} dot>
                                  {m.claimed ? 'Claimed' : 'Unclaimed'}
                                </Pill>
                              </td>
                              <td className="nowrap" title={m.delivered_at_ms ? fmtDateTime(m.delivered_at_ms) : undefined}>
                                {m.delivered_at_ms ? fmtRelative(m.delivered_at_ms) : '—'}
                              </td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  )}
                  {mail.claimed_ids.length > 0 ? (
                    <div className="chip-wrap">
                      <span className="mini-label">Claimed mailbox IDs</span>
                      <div className="chip-row">
                        {mail.claimed_ids.slice(0, 40).map((id, i) => (
                          <span className="chip mono" key={i}>
                            {text(id)}
                          </span>
                        ))}
                        {mail.claimed_ids.length > 40 ? <span className="dv-more">+{mail.claimed_ids.length - 40} more</span> : null}
                      </div>
                    </div>
                  ) : null}
                </div>
              )}
            </Section>
          </div>
        ) : null}

        {tab === 'technical' ? (
          <div className="stack-lg">
            <Section title="Account & identifiers" sub="Raw identifiers as reported by the API; primary names stay in the other tabs.">
              <dl className="tech-grid">
                <dt>Account</dt>
                <dd className="mono">{data.account}</dd>
                <dt>UID</dt>
                <dd className="mono">{data.uid !== null ? text(data.uid) : '—'}</dd>
                <dt>Account class</dt>
                <dd>
                  {detailClass ? (
                    <>
                      <span className={cx('pl-class', `pl-class-${detailClass}`)}>{CLASS_LABEL[detailClass]}</span>
                      {classBasis ? <span className="muted-text small"> · reported by backend (basis: <span className="mono">{classBasis}</span>)</span> : <span className="muted-text small"> · reported by backend</span>}
                    </>
                  ) : (
                    <span className="dv-empty">Not reported by the backend</span>
                  )}
                </dd>
                <dt>Map</dt>
                <dd>
                  {mapName ? <span>{mapName} </span> : null}
                  <span className="mono">{data.map_id !== null ? `#${text(data.map_id)}` : '—'}</span>
                </dd>
                <dt>Active task</dt>
                <dd>
                  {taskName ? <span>{taskName} </span> : null}
                  <span className="mono">{quests?.main ? `T${text(quests.main.task_id)} / S${quests.main.step_id !== null ? text(quests.main.step_id) : '—'}` : '—'}</span>
                </dd>
              </dl>
            </Section>

            <Section title="Save files" sub="Files reported in the world save directory for this account.">
              {files.length === 0 ? (
                <EmptyState compact icon="file" title="No files reported" hint="The backend reported no save files for this account — absent files are listed as absent, never fabricated." />
              ) : (
                <ul className="file-list">
                  {files.map((f, i) => (
                    <li key={`${f.name}-${i}`}>
                      <span className="file-icon" aria-hidden="true">
                        <Icon name="file" size={15} />
                      </span>
                      <span className="file-main">
                        <span className="mono break-all">{f.name}</span>
                        <span className="file-meta">
                          {fmtBytes(f.size)} · {f.modified_ms ? fmtRelative(f.modified_ms) : 'modified —'}
                        </span>
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </Section>

            <UnavailableOpsSection />
          </div>
        ) : null}
      </div>
    </div>
  );
}

function Vital({
  label,
  value,
  mono,
  sub,
  text: longText,
}: {
  label: string;
  value: string;
  mono?: boolean;
  sub?: string;
  text?: boolean;
}) {
  return (
    <div className="vital">
      <span className="vital-label">{label}</span>
      <span className={cx('vital-value', mono && 'mono', longText && 'is-text')}>{value}</span>
      {sub ? <span className="vital-sub mono">{sub}</span> : null}
    </div>
  );
}

function Section({
  title,
  sub,
  actions,
  children,
  className,
}: {
  title: string;
  sub?: string;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cx('dossier-section', className)}>
      <header className="dossier-section-head">
        <div className="dossier-section-head-text">
          <h2 className="dossier-section-title">{title}</h2>
          {sub ? <p className="dossier-section-sub">{sub}</p> : null}
        </div>
        {actions ? <div className="dossier-section-actions">{actions}</div> : null}
      </header>
      <div className="dossier-section-body">{children}</div>
    </section>
  );
}

function gemLabel(id: Id, catalog: Record<string, CatalogItem | null>): string {
  return catalog[itemKey(id)]?.name || fallbackItemLabel(id);
}

/* ================================================================== */
/* Developer Mode actions                                              */
/* ================================================================== */

type DevMode = 'add' | 'remove' | 'wallet';

function DeveloperActionsSection({
  player,
  gateway,
  gatewayUnknown,
  onDone,
}: {
  player: PlayerDetail;
  gateway: GatewayState;
  gatewayUnknown: boolean;
  onDone: () => void;
}) {
  const { user, features, openDevMode } = useSession();
  const [dialog, setDialog] = useState<DevMode | null>(null);
  const admin = isAdminRole(user.role);
  const devOn = user.developer_mode;
  const blockReason = gatewayBlockReason(gateway, player.online);
  const locked = !admin || !devOn || blockReason !== null;

  const itemFeature = findCapability(features, 'developer_mode');
  const itemBlocked = featureBlocks(itemFeature);
  const walletBlocked = itemBlocked;
  const walletFeature = itemFeature;
  const inventory = player.inventory ?? [];
  const ready = admin && devOn && !blockReason && !itemBlocked;
  const summaryHint = !admin
    ? 'Owner or admin role required — actions are read-only for this session.'
    : !devOn
      ? 'Developer Mode is off — enable it to unlock direct save edits.'
      : blockReason
        ? 'Disabled until the player is offline and both gateways are stopped.'
        : itemBlocked
          ? `${itemFeature?.label ?? 'Item mutations'} unavailable in this build.`
          : 'Ready — checkpointed offline edits with typed confirmation.';

  const [open, setOpen] = useState(ready);
  useEffect(() => {
    if (ready) setOpen(true);
  }, [ready]);

  return (
    <>
      {/* Collapsed by default unless every gate is open, so disabled controls stay secondary. */}
      <details className={cx('dev-section', 'dev-collapse', ready ? 'is-ready' : 'is-locked')} open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
        <summary className="dev-summary">
          <span className="dev-summary-text">
            <span className="dev-summary-title">
              <Icon name={ready ? 'key' : 'lock'} size={14} />
              Developer Mode actions
            </span>
            <span className="dev-summary-sub">{summaryHint}</span>
          </span>
          <span className="dev-summary-pills">
            <Pill tone={devOn ? 'gold' : 'muted'} icon={devOn ? 'key' : 'lock'} dot>
              {devOn ? 'Dev Mode ON' : 'Dev Mode OFF'}
            </Pill>
            {!admin ? (
              <Pill tone="muted" icon="lock">
                Restricted
              </Pill>
            ) : null}
            {ready ? (
              <Pill tone="ok" dot>
                Ready
              </Pill>
            ) : null}
          </span>
        </summary>
        <div className="dev-body stack-sm">
          <details className="dossier-disclosure">
            <summary>
              <Icon name="shield" size={14} />
              Safety requirements before writing
            </summary>
            <div className="dossier-disclosure-body">
              Direct save edits require an owner/admin session with Developer Mode, a typed confirmation token (<code className="mono">EDIT PLAYER</code>), an offline target and{' '}
              <strong>both</strong> the game gateway and recorder gateway stopped. Blueprint takes an automatic checkpoint before writing and records every change in the audit log.
            </div>
          </details>

          {!admin ? (
            <InlineAlert tone="info" icon="lock" compact title="Owner or admin required">
              Your role can inspect this save but cannot perform Developer Mode actions.
            </InlineAlert>
          ) : null}

          {admin && !devOn ? (
            <InlineAlert
              tone="info"
              icon="key"
              compact
              title="Developer Mode is off"
              actions={
                <button type="button" className="btn btn-sm" onClick={() => openDevMode(true)}>
                  Enable Developer Mode
                </button>
              }
            >
              Re-enter your password to unlock direct save edits for this session.
            </InlineAlert>
          ) : null}

          {blockReason ? (
            <InlineAlert tone="warn" icon="alertTriangle" compact title="Offline-only actions are disabled">
              {blockReason}
            </InlineAlert>
          ) : null}

          {admin && devOn && !blockReason && gatewayUnknown ? (
            <InlineAlert tone="info" compact>
              Gateway status could not be confirmed from the service list. The server still refuses mutations while either gateway is running.
            </InlineAlert>
          ) : null}

          {itemFeature && itemFeature.status !== 'implemented' ? (
            <InlineAlert tone={itemBlocked ? 'warn' : 'gold'} compact icon={itemBlocked ? 'ban' : 'info'} title={`${itemFeature.label || 'Developer Mode'} — ${itemFeature.status.replace('_', ' ')}`}>
              {itemFeature.note || 'Developer Mode offline edits are partially implemented in this build.'}
            </InlineAlert>
          ) : null}

          <div className="dev-actions">
            <DevActionRow
              icon="plus"
              title="Add item"
              desc="Grant a catalog item stack to this save."
              disabled={locked || itemBlocked}
              disabledNote={
                itemBlocked
                  ? `${itemFeature?.label ?? 'Item mutations'}: ${itemFeature?.note || 'unavailable in this build'}.`
                  : undefined
              }
              onClick={() => setDialog('add')}
            />
            <DevActionRow
              icon="minus"
              title="Remove item"
              desc="Remove a quantity from an inventory stack."
              disabled={locked || itemBlocked || inventory.length === 0}
              disabledNote={
                itemBlocked
                  ? `${itemFeature?.label ?? 'Item mutations'}: ${itemFeature?.note || 'unavailable in this build'}.`
                  : inventory.length === 0
                    ? 'Inventory is empty — nothing to remove.'
                    : undefined
              }
              onClick={() => setDialog('remove')}
            />
            <DevActionRow
              icon="coins"
              title="Adjust wallet"
              desc="Add, subtract or set a currency balance."
              disabled={locked || walletBlocked}
              disabledNote={
                walletBlocked
                  ? `${walletFeature?.label ?? 'Wallet mutations'}: ${walletFeature?.note || 'unavailable in this build'}.`
                  : undefined
              }
              onClick={() => setDialog('wallet')}
            />
          </div>

          {itemFeature && !itemBlocked && itemFeature.status === 'partial' ? (
            <p className="fine-print">
              Capability note — {itemFeature.label}: {itemFeature.note || 'partially implemented.'}
            </p>
          ) : null}
        </div>
      </details>

      {dialog ? (
        <DevActionDialog
          mode={dialog}
          player={player}
          onClose={() => setDialog(null)}
          onDone={onDone}
        />
      ) : null}
    </>
  );
}

function DevActionRow({
  icon,
  title,
  desc,
  disabled,
  disabledNote,
  onClick,
}: {
  icon: 'plus' | 'minus' | 'coins';
  title: string;
  desc: string;
  disabled: boolean;
  disabledNote?: string;
  onClick: () => void;
}) {
  return (
    <div className={cx('dev-action', disabled && 'is-disabled')}>
      <span className="dev-action-icon" aria-hidden="true">
        <Icon name={icon} size={16} />
      </span>
      <span className="dev-action-text">
        <span className="dev-action-title">{title}</span>
        <span className="dev-action-desc">{disabled && disabledNote ? disabledNote : desc}</span>
      </span>
      <button type="button" className="btn btn-sm" onClick={onClick} disabled={disabled} title={disabled ? disabledNote : desc}>
        Open
      </button>
    </div>
  );
}

function DevActionDialog({
  mode,
  player,
  onClose,
  onDone,
}: {
  mode: DevMode;
  player: PlayerDetail;
  onClose: () => void;
  onDone: () => void;
}) {
  const toast = useToast();
  const inventory = player.inventory ?? [];
  const wallet = player.wallet ?? [];
  const confirmWord = DEV_CONFIRM_TOKEN;

  const [pickedItem, setPickedItem] = useState<{ id: Id; name: string; category: string | null; rarity: number | null; icon_url: string | null } | null>(null);
  const [count, setCount] = useState<number | null>(1);
  const [invIndex, setInvIndex] = useState(0);
  const [walletMode, setWalletMode] = useState<'add' | 'subtract' | 'set'>('add');
  const [moneyType, setMoneyType] = useState<string>(wallet[0] ? text(wallet[0].money_type) : '');
  const [amount, setAmount] = useState<number | null>(null);
  const [typed, setTyped] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<unknown>(null);

  const inv = inventory[invIndex] ?? null;
  const countValue = count ?? 0;
  const amountValue = amount ?? 0;
  const matchedWallet = wallet.find((w) => text(w.money_type) === moneyType.trim());
  const currentBalance = matchedWallet ? matchedWallet.amount : 0;
  const walletDeltaValue = walletDelta(walletMode, amountValue, currentBalance);

  const validation: string | null = (() => {
    if (mode === 'add') {
      if (!pickedItem) return 'Choose a catalog item first.';
      if (!/^\d+$/.test(text(pickedItem.id))) return 'Developer Mode item edits require a numeric item ID from progression.json.';
      if (!Number.isInteger(countValue) || countValue < 1 || countValue > DEV_ITEM_COUNT_MAX) {
        return `Quantity must be a whole number between 1 and ${fmtNumber(DEV_ITEM_COUNT_MAX, true)}.`;
      }
      return null;
    }
    if (mode === 'remove') {
      if (!inv) return 'Choose an inventory stack.';
      if (!/^\d+$/.test(text(inv.item_id))) return 'Developer Mode item edits require a numeric item ID.';
      if (!Number.isInteger(countValue) || countValue < 1 || countValue > DEV_ITEM_COUNT_MAX) {
        return `Quantity must be a whole number between 1 and ${fmtNumber(DEV_ITEM_COUNT_MAX, true)}.`;
      }
      if (countValue > inv.count) return `Only ${inv.count} owned in this stack.`;
      return null;
    }
    if (!moneyType.trim()) return 'Enter the money type ID to adjust.';
    if (!Number.isInteger(amountValue) || amountValue < 0) return 'Amount must be a whole number of 0 or more.';
    if (walletMode !== 'set' && amountValue < 1) return 'Amount must be at least 1.';
    if (walletDeltaValue === 0) return 'The new amount equals the current balance — enter a different value.';
    if (Math.abs(walletDeltaValue) > DEV_WALLET_DELTA_MAX) return `The adjustment must stay within ±${fmtNumber(DEV_WALLET_DELTA_MAX, true)}.`;
    if (currentBalance + walletDeltaValue < 0) return `This would make the balance negative (current balance ${fmtNumber(currentBalance, true)}).`;
    return null;
  })();

  const confirmOk = typed.trim() === confirmWord && !validation && !busy && result === null;

  const submit = async () => {
    if (!confirmOk) return;
    setBusy(true);
    setError(null);
    try {
      let res: unknown;
      if (mode === 'add' && pickedItem) {
        res = await api(devItemsPath(player.account), {
          method: 'POST',
          body: { op: 'add', item_id: coerceItemId(pickedItem.id), count: countValue, confirm: DEV_CONFIRM_TOKEN },
        });
      } else if (mode === 'remove' && inv) {
        res = await api(devItemsPath(player.account), {
          method: 'POST',
          body: { op: 'remove', item_id: coerceItemId(inv.item_id), count: countValue, confirm: DEV_CONFIRM_TOKEN },
        });
      } else {
        res = await api(devWalletPath(player.account), {
          method: 'POST',
          body: { money_type: coerceItemId(moneyType.trim()), delta: walletDeltaValue, confirm: DEV_CONFIRM_TOKEN },
        });
      }
      setResult(res ?? { ok: true });
      toast.push(`Save for ${player.account} was updated. An automatic checkpoint was requested.`, 'ok', mode === 'add' ? 'Item added' : mode === 'remove' ? 'Item removed' : 'Wallet adjusted');
      onDone();
    } catch (err) {
      setError(toApiError(err).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      onClose={() => {
        if (!busy) onClose();
      }}
      dismissible={!busy}
      bodyClassName="dev-action-body"
      eyebrow="Developer Mode · offline mutation"
      title={mode === 'add' ? `Add item · ${player.account}` : mode === 'remove' ? `Remove item · ${player.account}` : `Adjust wallet · ${player.account}`}
      size="md"
      footer={
        result !== null ? (
          <button type="button" className="btn btn-primary" onClick={onClose}>
            Close
          </button>
        ) : (
          <>
            <button type="button" className="btn" onClick={onClose} disabled={busy}>
              Cancel
            </button>
            <button type="button" className="btn btn-primary" onClick={submit} disabled={!confirmOk}>
              {busy ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="key" size={15} />}
              {busy ? 'Applying…' : mode === 'add' ? 'Add item to save' : mode === 'remove' ? 'Remove item from save' : 'Adjust wallet'}
            </button>
          </>
        )
      }
    >
      {result !== null ? (
        <div className="stack">
          <InlineAlert tone="ok" title="Change applied">
            The server accepted the mutation and returned the receipt below. The player dossier has been refreshed.
          </InlineAlert>
          <div className="panel-inset">
            <span className="mini-label">Server response</span>
            <DataValue value={result} empty="No response body" />
          </div>
        </div>
      ) : (
        <div className="form-stack">
          <InlineAlert tone="gold" icon="shield" compact title="Automatic checkpoint + offline requirement">
            Blueprint snapshots <strong className="mono">{player.account}</strong> before writing. The player must be offline and <strong>both</strong> the game
            gateway and recorder gateway must be stopped; the server re-verifies both and refuses the write otherwise. Items must exist in{' '}
            <code className="mono">progression.json</code>.
          </InlineAlert>

          {mode === 'add' ? (
            <>
              <Field label="Catalog item" required hint={pickedItem ? undefined : 'Search the catalog by name or ID.'}>
                {pickedItem ? (
                  <div className="picked-row">
                    <ItemIcon item={{ ...pickedItem, icon_url: pickedItem.icon_url }} size="sm" />
                    <span className="picked-text">
                      <span className="picked-name">{pickedItem.name}</span>
                      <span className="picked-meta mono">
                        #{text(pickedItem.id)} · {pickedItem.category || 'uncategorized'}
                      </span>
                    </span>
                    <button type="button" className="btn btn-sm btn-ghost" onClick={() => setPickedItem(null)}>
                      Change
                    </button>
                  </div>
                ) : (
                  <ItemPicker
                    ariaLabel="Search catalog items to add"
                    autoFocus
                    onPick={(item) => {
                      rememberItems([item]);
                      setPickedItem({ id: item.id, name: item.name, category: item.category, rarity: item.rarity, icon_url: item.icon_url });
                    }}
                  />
                )}
              </Field>
              <Field label="Quantity" htmlFor="dev-add-count" required hint={`Whole number, 1 to ${fmtNumber(DEV_ITEM_COUNT_MAX, true)}. Stacks are merged by the server.`}>
                <NumberField id="dev-add-count" value={count} onChange={setCount} integer min={1} max={DEV_ITEM_COUNT_MAX} />
              </Field>
            </>
          ) : null}

          {mode === 'remove' ? (
            <>
              <Field label="Inventory stack" htmlFor="dev-remove-item" required>
                <select id="dev-remove-item" className="select" value={invIndex} onChange={(e) => setInvIndex(Number(e.target.value))} disabled={inventory.length === 0} autoFocus>
                  {inventory.map((entry, i) => (
                    <option key={`${text(entry.item_id)}-${i}`} value={i}>
                      {entry.name || fallbackItemLabel(entry.item_id)} — #{text(entry.item_id)} · owned {entry.count}
                    </option>
                  ))}
                </select>
              </Field>
              <Field
                label="Quantity"
                htmlFor="dev-remove-count"
                required
                error={validation && inv && countValue > inv.count ? validation : undefined}
                hint={inv ? `Owned in this stack: ${inv.count}. The remaining count stays in the stack.` : undefined}
              >
                <NumberField id="dev-remove-count" value={count} onChange={setCount} integer min={1} max={Math.max(1, Math.min(DEV_ITEM_COUNT_MAX, inv?.count ?? 1))} />
              </Field>
            </>
          ) : null}

          {mode === 'wallet' ? (
            <>
              <Field label="Money type" htmlFor="dev-wallet-type" required hint={`Current balance: ${matchedWallet ? fmtNumber(matchedWallet.amount, true) : 'not held on this save'}.`}>
                <input
                  id="dev-wallet-type"
                  className="input mono"
                  type="text"
                  list="dev-wallet-types"
                  value={moneyType}
                  onChange={(e) => setMoneyType(e.target.value)}
                  placeholder="e.g. 1"
                  autoComplete="off"
                  spellCheck={false}
                  autoFocus
                />
                <datalist id="dev-wallet-types">
                  {wallet.map((w) => (
                    <option key={text(w.money_type)} value={text(w.money_type)} />
                  ))}
                </datalist>
              </Field>
              <Field label="Adjustment">
                <Segmented
                  ariaLabel="Wallet adjustment mode"
                  value={walletMode}
                  onChange={setWalletMode}
                  options={[
                    { value: 'add', label: 'Add' },
                    { value: 'subtract', label: 'Subtract' },
                    { value: 'set', label: 'Set to' },
                  ]}
                />
              </Field>
              <Field
                label="Amount"
                htmlFor="dev-wallet-amount"
                required
                error={validation && amount !== null && moneyType.trim() ? validation : undefined}
                hint={
                  walletMode === 'set'
                    ? `Balance becomes the amount you enter (currently ${fmtNumber(currentBalance, true)}). The server receives delta ${walletDeltaValue >= 0 ? '+' : ''}${fmtNumber(walletDeltaValue, true)}.`
                    : `Sent to the server as a signed delta (${walletMode === 'add' ? '+' : '−'}${fmtNumber(amountValue, true)}). Current balance: ${fmtNumber(currentBalance, true)}.`
                }
              >
                <NumberField id="dev-wallet-amount" value={amount} onChange={setAmount} integer min={walletMode === 'set' ? 0 : 1} max={DEV_WALLET_DELTA_MAX} placeholder={walletMode === 'set' ? '0' : '1'} />
              </Field>
            </>
          ) : null}

          {validation && !(mode === 'wallet' && amount === null) ? (
            <InlineAlert tone="warn" compact>
              {validation}
            </InlineAlert>
          ) : null}
          {error ? (
            <InlineAlert tone="danger" compact title="The server rejected the change">
              {error}
            </InlineAlert>
          ) : null}

          <div className="confirm-gate">
            <label className="field-label" htmlFor="dev-confirm">
              Type <code className="token">{confirmWord}</code> to confirm
            </label>
            <input
              id="dev-confirm"
              className="input mono"
              type="text"
              value={typed}
              onChange={(e) => setTyped(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && confirmOk) {
                  e.preventDefault();
                  void submit();
                }
              }}
              placeholder={confirmWord}
              autoComplete="off"
              autoCapitalize="characters"
              spellCheck={false}
              disabled={busy}
            />
          </div>
        </div>
      )}
    </Modal>
  );
}

/* ================================================================== */
/* Unavailable operations (capability-driven)                          */
/* ================================================================== */

function UnavailableOpsSection() {
  const { features } = useSession();
  const ops: { label: string; id: string; fallback: string }[] = [
    { label: 'Kick player', id: 'kick_player', fallback: 'Not exposed by the game gateway in v1.' },
    { label: 'Ban player', id: 'ban_player', fallback: 'Not exposed by the game gateway in v1.' },
    { label: 'Unban player', id: 'unban_player', fallback: 'Not exposed by the game gateway in v1.' },
    { label: 'Password reset', id: 'password_reset', fallback: 'Not exposed by the game gateway in v1.' },
    { label: 'Account creation', id: 'account_creation', fallback: 'Not exposed by the game gateway in v1.' },
  ];
  return (
    <Section title="Not available in this version" sub="Capability-driven operations the server cannot honour in v1. Controls are never rendered for them.">
      <div className="stack-sm">
        <ul className="cap-ops">
          {ops.map((op) => {
            const feature = findCapability(features, op.id);
            const blocked = feature ? featureBlocks(feature) : true;
            return (
              <li key={op.label} className="cap-op">
                <span className="cap-op-icon" aria-hidden="true">
                  <Icon name="ban" size={15} />
                </span>
                <span className="cap-op-text">
                  <span className="cap-op-title">
                    {op.label}
                    <Pill tone={blocked ? 'muted' : feature?.status === 'partial' ? 'warn' : 'ok'}>{feature ? feature.status.replace('_', ' ') : 'unavailable'}</Pill>
                  </span>
                  <span className="cap-op-note">{feature ? feature.note || feature.label : op.fallback}</span>
                </span>
              </li>
            );
          })}
        </ul>
        <p className="fine-print">
          Reward delivery through Sparrow Post is the supported moderation path in v1. Blueprint never renders controls the server cannot honour.
        </p>
        <a className="btn btn-sm card-link" href={routeHref('sparrow')}>
          <Icon name="send" size={14} /> Open Sparrow Post
        </a>
      </div>
    </Section>
  );
}

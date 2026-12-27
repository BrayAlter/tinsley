import { useEffect, useMemo, useState } from 'react';
import { api, toApiError } from '../api';
import { useAsync, useDebounced } from '../hooks';
import {
  normalizePlayerDetail,
  normalizePlayerList,
  normalizeServices,
  normalizeTeam,
} from '../normalize';
import { deriveGateway, DEV_CONFIRM_TOKEN, DEV_ITEM_COUNT_MAX, DEV_WALLET_DELTA_MAX, devItemsPath, devWalletPath, gatewayBlockReason, coerceItemId, walletDelta } from '../dev';
import type { GatewayState } from '../dev';
import { fallbackItemLabel, itemKey, rememberItems, useItemNames } from '../names';
import type { Id, PlayerDetail, PlayerListResponse, PlayerSummary, ServiceStatus } from '../types';
import { routeHref, encodePath } from '../router';
import type { Route } from '../router';
import { featureBlocks, findCapability, isAdminRole, isStaffRole, useSession } from '../session';
import {
  cx,
  fmtBytes,
  fmtDateTime,
  fmtNumber,
  fmtRelative,
  text,
} from '../format';
import { Icon } from '../components/Icons';
import { ItemIcon, ItemPicker } from '../components/CatalogBits';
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
  PageHeader,
  Pagination,
  Pill,
  Segmented,
  SkeletonRows,
  SubHead,
} from '../components/ui';

/* ================================================================== */
/* List view                                                           */
/* ================================================================== */

type StatusFilter = 'all' | 'online' | 'offline';

interface PlayerListResult {
  total: number;
  players: PlayerSummary[];
  aggregate: { scanned: number; total: number } | null;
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
  const [offset, setOffset] = useState(0);
  const [limit, setLimit] = useState(25);

  useEffect(() => {
    setOffset(0);
  }, [debouncedQuery]);

  const state = useAsync<PlayerListResult>(async (signal) => {
    const q = `q=${encodeURIComponent(debouncedQuery)}`;
    if (statusFilter === 'all') {
      const page = normalizePlayerList(
        await api<PlayerListResponse>(`/api/players?limit=${limit}&offset=${offset}&${q}`, { signal }),
      );
      return { total: page.total, players: page.players, aggregate: null };
    }
    // The list endpoint has no status filter, so filtering honestly means scanning
    // the matching result set in pages (bounded) and filtering client-side.
    let off = 0;
    let all: PlayerSummary[] = [];
    let total = 0;
    for (;;) {
      const page = normalizePlayerList(
        await api<PlayerListResponse>(`/api/players?limit=${AGGREGATE_PAGE}&offset=${off}&${q}`, { signal }),
      );
      total = page.total;
      all = all.concat(page.players);
      off += page.players.length;
      if (page.players.length === 0 || all.length >= total || off >= AGGREGATE_CAP) break;
    }
    const filtered = all.filter((p) => (statusFilter === 'online' ? p.online : !p.online));
    return {
      total: filtered.length,
      players: filtered.slice(offset, offset + limit),
      aggregate: { scanned: all.length, total },
    };
  }, [debouncedQuery, statusFilter, offset, limit]);

  const { data, error, loading, reload, loadedAt } = state;

  const onStatus = (next: StatusFilter) => {
    setStatusFilter(next);
    setOffset(0);
  };
  const onLimit = (next: number) => {
    setLimit(next);
    setOffset(0);
  };

  return (
    <>
      <PageHeader
        eyebrow="Command Center"
        title="Players"
        description="Real save data from the world directory: progression, roster, current tasks and wallet at a glance. Select an account to open its full dossier."
        actions={
          <>
            {loadedAt ? <span className="meta-stamp">Updated {fmtRelative(loadedAt)}</span> : null}
            <button type="button" className="btn btn-sm" onClick={() => reload(true)} disabled={loading}>
              <Icon name="refresh" size={15} />
              {loading && data ? 'Refreshing…' : 'Refresh'}
            </button>
          </>
        }
      />

      <Card flush>
        <div className="toolbar">
          <div className="toolbar-group grow">
            <label className="sr-only" htmlFor="players-search">
              Search players by account
            </label>
            <div className="search-input search-input-lg">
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
          </div>
          <div className="toolbar-group">
            <span className="toolbar-label" id="players-status-label">
              Status
            </span>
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
            <div className="toolbar-meta">
              <span className="toolbar-count">{fmtNumber(data.total, true)}</span>
              <span className="toolbar-count-label">accounts</span>
            </div>
          ) : null}
        </div>

        {data?.aggregate ? (
          <div className="table-note">
            <Icon name="info" size={14} />
            Status filter scanned {fmtNumber(data.aggregate.scanned, true)} of {fmtNumber(data.aggregate.total, true)} matching accounts
            {data.aggregate.total > data.aggregate.scanned ? ' (bounded scan — narrow the search for complete coverage)' : ''}.
          </div>
        ) : null}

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
              title={debouncedQuery ? `No players match “${debouncedQuery}”` : statusFilter !== 'all' ? `No ${statusFilter} accounts in this result set` : 'No player saves found'}
              hint={
                debouncedQuery
                  ? 'Account names are matched by the server. Try a shorter fragment or clear the search.'
                  : statusFilter !== 'all'
                    ? 'Switch the status filter back to All to see every account.'
                    : 'Blueprint reads accounts from the world save directory. Once saves exist they will appear here.'
              }
              action={
                debouncedQuery || statusFilter !== 'all' ? (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => {
                      setQuery('');
                      setStatusFilter('all');
                    }}
                  >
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
            <div className="table-wrap">
              <table className="table table-hover players-table">
                <thead>
                  <tr>
                    <th scope="col">Account</th>
                    <th scope="col">Status</th>
                    <th scope="col" className="num">Level</th>
                    <th scope="col" className="num">World level</th>
                    <th scope="col" className="num">Team EXP</th>
                    <th scope="col" className="num">Map</th>
                    <th scope="col">Current task</th>
                    <th scope="col" className="num">Roster</th>
                    <th scope="col" className="num">Completed</th>
                    <th scope="col">Modified</th>
                  </tr>
                </thead>
                <tbody>
                  {data.players.map((p) => (
                    <tr key={p.account}>
                      <td>
                        <a className="row-link mono" href={routeHref(`players/${encodePath(p.account)}`)}>
                          {p.account}
                        </a>
                        <div className="cell-sub mono">
                          UID {p.uid !== null ? text(p.uid) : '—'}
                          {p.synthetic ? ' · synthetic' : ''}
                        </div>
                      </td>
                      <td>
                        <div className="pill-row">
                          <Pill tone={p.online ? 'ok' : 'muted'} dot>
                            {p.online ? 'Online' : 'Offline'}
                          </Pill>
                          {p.synthetic ? (
                            <Pill tone="gold" title="Synthetic or derived test data reported by the backend">
                              Synthetic
                            </Pill>
                          ) : null}
                        </div>
                      </td>
                      <td className="num mono">{fmtNumber(p.level, true)}</td>
                      <td className="num mono">{fmtNumber(p.world_level, true)}</td>
                      <td className="num mono">{fmtNumber(p.team_exp, true)}</td>
                      <td className="num mono">{p.map_id !== null ? text(p.map_id) : '—'}</td>
                      <td>
                        {p.current_task ? (
                          <span className="mono task-chip">
                            T{text(p.current_task.task_id)} <span className="sep">/</span> S{text(p.current_task.step_id)}
                          </span>
                        ) : (
                          <span className="dv-empty">—</span>
                        )}
                      </td>
                      <td className="num mono">{fmtNumber(p.roster_count, true)}</td>
                      <td className="num mono">{fmtNumber(p.completed_tasks, true)}</td>
                      <td className="nowrap" title={p.modified_ms ? fmtDateTime(p.modified_ms) : undefined}>
                        {p.modified_ms ? fmtRelative(p.modified_ms) : '—'}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <Pagination offset={offset} limit={limit} total={data.total} onOffset={setOffset} onLimit={onLimit} busy={loading} />
          </>
        ) : null}
      </Card>
    </>
  );
}

/* ================================================================== */
/* Detail view                                                         */
/* ================================================================== */

function PlayerDetailView({ account }: { account: string }) {
  const { user } = useSession();
  const staff = isStaffRole(user.role);
  const { data, error, loading, reload, loadedAt } = useAsync<PlayerDetail>(
    (signal) => api<PlayerDetail>(`/api/players/${encodeURIComponent(account)}`, { signal }).then(normalizePlayerDetail),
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
  const allItemIds = useMemo<Id[]>(() => [...inventory.map((i) => i.item_id), ...gemItemIds], [inventory, gemItemIds]);
  const names = useItemNames(allItemIds);

  const refresh = () => {
    reload(true);
    servicesState.reload(true);
  };

  const header = (
    <PageHeader
      eyebrow={
        <>
          <a className="crumb-link" href={routeHref('players')}>
            <Icon name="arrowLeft" size={13} /> Players
          </a>
          <span className="crumb-sep">/</span>
          Dossier
        </>
      }
      title={<span className="mono title-mono">{account}</span>}
      description="Everything Blueprint can read from this account's save and mail state. Read-only unless Developer Mode actions are enabled below."
      meta={
        data ? (
          <>
            <Pill tone={data.online ? 'ok' : 'muted'} dot>
              {data.online ? 'Online' : 'Offline'}
            </Pill>
            {loadedAt ? <span className="meta-stamp">Loaded {fmtRelative(loadedAt)}</span> : null}
          </>
        ) : null
      }
      actions={
        <>
          <a className="btn btn-sm" href={routeHref('players')}>
            <Icon name="arrowLeft" size={15} />
            All players
          </a>
          <button type="button" className="btn btn-sm" onClick={refresh} disabled={loading}>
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
        </>
      }
    />
  );

  if (loading && !data) {
    return (
      <>
        {header}
        <div className="card">
          <SkeletonRows rows={10} />
        </div>
      </>
    );
  }

  if (!data) {
    const notFound = error?.status === 404;
    return (
      <>
        {header}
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
      </>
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

  return (
    <>
      {header}

      {error ? (
        <div className="stack-sm">
          <InlineAlert tone="warn" compact>
            Refresh failed — showing the last successful snapshot: {error.message}
          </InlineAlert>
        </div>
      ) : null}

      <div className="mini-stats">
        <MiniStat label="Level" value={fmtNumber(data.level, true)} />
        <MiniStat label="World level" value={fmtNumber(data.world_level, true)} />
        <MiniStat label="Team EXP" value={fmtNumber(data.team_exp, true)} />
        <MiniStat label="Stamina" value={fmtNumber(data.stamina, true)} />
        <MiniStat label="Map" value={data.map_id !== null ? text(data.map_id) : '—'} mono />
        <MiniStat label="UID" value={data.uid !== null ? text(data.uid) : '—'} mono />
        <MiniStat label="Roster" value={fmtNumber(roster.length, true)} />
        <MiniStat label="Completed tasks" value={fmtNumber(quests?.completed_count, true)} />
      </div>

      <div className="grid grid-detail">
        <div className="col-span-2 stack">
          <Card eyebrow="Progression" title="Quests & tasks" actions={quests?.main ? <Pill tone="gold" mono>Task {text(quests.main.task_id)}</Pill> : null}>
            {!quests ? (
              <EmptyState compact icon="map" title="No quest state recorded" hint="This save has no readable quest progress block." />
            ) : (
              <div className="stack">
                <div className="quest-main-grid">
                  <div className="quest-main-cell">
                    <span className="mini-label">Main task</span>
                    <span className="quest-main-value mono">{quests.main ? `#${text(quests.main.task_id)}` : '—'}</span>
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
                  <SubHead title="Active side tasks" hint="Side tasks currently accepted on this save." />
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
          </Card>

          <Card eyebrow="Roster" title="Characters" actions={<span className="meta-stamp">{characters.length} owned · {roster.length} in roster</span>}>
            {characters.length === 0 ? (
              <EmptyState compact icon="users" title="No characters recorded" hint="The save contains no character entries." />
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Instance</th>
                      <th scope="col">Character</th>
                      <th scope="col" className="num">Level</th>
                      <th scope="col" className="num">Break level</th>
                      <th scope="col">Motive stone</th>
                    </tr>
                  </thead>
                  <tbody>
                    {characters.map((c, i) => (
                      <tr key={`${text(c.inst_id)}-${i}`}>
                        <td className="mono">#{text(c.inst_id)}</td>
                        <td className="mono">#{text(c.character_id)}</td>
                        <td className="num mono">{fmtNumber(c.level, true)}</td>
                        <td className="num mono">{fmtNumber(c.break_level, true)}</td>
                        <td className="mono">{c.motive_uniq_id !== null ? text(c.motive_uniq_id) : '—'}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            <div className="sub-block">
              <SubHead title="Roster" hint="Character IDs currently assigned to the roster." />
              {roster.length === 0 ? (
                <p className="muted-text">Roster is empty.</p>
              ) : (
                <div className="chip-row">
                  {roster.map((r, i) => (
                    <span className="chip mono" key={`${text(r)}-${i}`}>
                      #{text(r)}
                    </span>
                  ))}
                </div>
              )}
            </div>
          </Card>

          <Card eyebrow="Squad" title="Team & reactor gems">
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
                          slot.members.map((m, mi) => (
                            <div className="team-member" key={`${text(m.inst_id)}-${mi}`}>
                              <div className="team-member-head">
                                <span className="mono">char #{text(m.character_id)}</span>
                                <span className="mono muted-text">inst #{text(m.inst_id)}</span>
                              </div>
                              {m.gems.length === 0 ? (
                                <span className="muted-text small">No gems socketed.</span>
                              ) : (
                                <div className="chip-row">
                                  {m.gems.map((g, gi) => (
                                    <span className="gem-chip" key={gi} title={`State: ${text(g.state) || '—'}`}>
                                      <span className="gem-slot mono">S{text(g.slot)}</span>
                                      <span className="gem-name">{gemLabel(g.item_id, names)}</span>
                                    </span>
                                  ))}
                                </div>
                              )}
                            </div>
                          ))
                        )}
                      </div>
                    ))}
                  </div>
                ) : null}

                {reactorGems.length > 0 ? (
                  <div>
                    <SubHead title="Reactor gems" hint="Gems socketed in the reactor, with their instance and state." />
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
                                {gemLabel(g.item_id, names)} <span className="mono muted-text small">#{text(g.item_id)}</span>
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
          </Card>

          <Card
            eyebrow="Inventory"
            title="Items"
            flush
            actions={<span className="meta-stamp">{inventory.reduce((sum, i) => sum + (i.count || 0), 0).toLocaleString()} items across {inventory.length} stacks</span>}
          >
            {inventory.length === 0 ? (
              <div className="pad">
                <EmptyState compact icon="package" title="Inventory is empty" hint={data.inventory === null ? 'The save did not expose an inventory block.' : 'No item stacks are stored on this save.'} />
              </div>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact table-hover">
                  <thead>
                    <tr>
                      <th scope="col">Item</th>
                      <th scope="col">Category</th>
                      <th scope="col">Item ID</th>
                      <th scope="col" className="num">Count</th>
                      <th scope="col"><span className="sr-only">Catalog</span></th>
                    </tr>
                  </thead>
                  <tbody>
                    {inventory.map((inv, i) => {
                      const label = inv.name || names[itemKey(inv.item_id)]?.name || fallbackItemLabel(inv.item_id);
                      const category = inv.category || names[itemKey(inv.item_id)]?.category || '—';
                      const rarity = names[itemKey(inv.item_id)]?.rarity ?? null;
                      return (
                        <tr key={`${text(inv.item_id)}-${i}`}>
                          <td>
                            <span className="cell-item">
                              <ItemIcon item={{ id: inv.item_id, name: label, category, rarity }} size="xs" />
                              <span>{label}</span>
                            </span>
                          </td>
                          <td className="muted-text">{category}</td>
                          <td className="mono">{text(inv.item_id)}</td>
                          <td className="num mono">{fmtNumber(inv.count, true)}</td>
                          <td className="cell-action">
                            <a className="icon-btn" href={routeHref(`catalog/item/${encodePath(text(inv.item_id))}`)} title="Open in Game Catalog" aria-label={`Open ${label} in Game Catalog`}>
                              <Icon name="arrowUpRight" size={15} />
                            </a>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
        </div>

        <div className="stack">
          <Card eyebrow="Currencies" title="Wallet" flush>
            {wallet.length === 0 ? (
              <div className="pad">
                <EmptyState compact icon="coins" title="No wallet entries" hint={data.wallet === null ? 'The save did not expose a wallet block.' : 'No currency balances are stored on this save.'} />
              </div>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Money type</th>
                      <th scope="col" className="num">Balance</th>
                    </tr>
                  </thead>
                  <tbody>
                    {wallet.map((w, i) => (
                      <tr key={`${text(w.money_type)}-${i}`}>
                        <td className="mono">{text(w.money_type)}</td>
                        <td className="num mono">{fmtNumber(w.amount, true)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>

          <Card eyebrow="Mailbox" title="Mail claim status" actions={mail ? <Pill tone="muted" mono>{mail.admin_mails.length} admin mails</Pill> : null}>
            {!mail ? (
              <EmptyState compact icon="mail" title="No mail state" hint="The save did not expose mailbox claim data." />
            ) : (
              <div className="stack-sm">
                <div className="mail-counts">
                  <div className="mail-count">
                    <span className="mini-label">Claimed IDs</span>
                    <span className="mail-count-value mono">{fmtNumber(mail.claimed_ids.length, true)}</span>
                  </div>
                  <div className="mail-count">
                    <span className="mini-label">Deleted IDs</span>
                    <span className="mail-count-value mono">{fmtNumber(mail.deleted_ids.length, true)}</span>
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
                <div className="chip-wrap">
                  {mail.claimed_ids.length > 0 ? (
                    <>
                      <span className="mini-label">Claimed mailbox IDs</span>
                      <div className="chip-row">
                        {mail.claimed_ids.slice(0, 40).map((id, i) => (
                          <span className="chip mono" key={i}>
                            {text(id)}
                          </span>
                        ))}
                        {mail.claimed_ids.length > 40 ? <span className="dv-more">+{mail.claimed_ids.length - 40} more</span> : null}
                      </div>
                    </>
                  ) : null}
                </div>
              </div>
            )}
          </Card>

          <Card eyebrow="Save files" title="Files">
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
          </Card>

          <DeveloperActionsCard
            player={data}
            gateway={gateway}
            gatewayUnknown={gatewayUnknown}
            onDone={() => {
              reload(true);
              servicesState.reload(true);
            }}
          />

          <UnavailableOpsCard />
        </div>
      </div>
    </>
  );
}

function MiniStat({ label, value, mono }: { label: string; value: string; mono?: boolean }) {
  return (
    <div className="mini-stat">
      <span className="mini-label">{label}</span>
      <span className={cx('mini-value', mono && 'mono')}>{value}</span>
    </div>
  );
}

function gemLabel(id: Id, names: Record<string, { name: string } | null>): string {
  return names[itemKey(id)]?.name || fallbackItemLabel(id);
}

/* ================================================================== */
/* Developer Mode actions                                              */
/* ================================================================== */

type DevMode = 'add' | 'remove' | 'wallet';

function DeveloperActionsCard({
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

  return (
    <Card
      eyebrow="Elevated"
      title="Developer Mode actions"
      actions={
        <Pill tone={devOn ? 'gold' : 'muted'} icon={devOn ? 'key' : 'lock'} dot>
          {devOn ? 'Dev Mode ON' : 'Dev Mode OFF'}
        </Pill>
      }
    >
      <div className="stack-sm">
        <InlineAlert tone="gold" icon="shield" compact>
          Direct save edits require an owner/admin session with Developer Mode, a typed confirmation token (<code className="mono">EDIT PLAYER</code>), an offline
          target and <strong>both</strong> the game gateway and recorder gateway stopped. Blueprint takes an automatic checkpoint before writing and records every
          change in the audit log.
        </InlineAlert>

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

      {dialog ? (
        <DevActionDialog
          mode={dialog}
          player={player}
          onClose={() => setDialog(null)}
          onDone={onDone}
        />
      ) : null}
    </Card>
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

function UnavailableOpsCard() {
  const { features } = useSession();
  const ops: { label: string; id: string; fallback: string }[] = [
    { label: 'Kick player', id: 'kick_player', fallback: 'Not exposed by the game gateway in v1.' },
    { label: 'Ban player', id: 'ban_player', fallback: 'Not exposed by the game gateway in v1.' },
    { label: 'Unban player', id: 'unban_player', fallback: 'Not exposed by the game gateway in v1.' },
    { label: 'Password reset', id: 'password_reset', fallback: 'Not exposed by the game gateway in v1.' },
    { label: 'Account creation', id: 'account_creation', fallback: 'Not exposed by the game gateway in v1.' },
  ];
  return (
    <Card eyebrow="Capabilities" title="Not available in this version">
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
    </Card>
  );
}

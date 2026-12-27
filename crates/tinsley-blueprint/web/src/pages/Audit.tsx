import { useEffect, useMemo, useState } from 'react';
import { api } from '../api';
import { useAsync, useDebounced } from '../hooks';
import { normalizeAuditEntries } from '../normalize';
import type { AuditEntry } from '../types';
import { isAdminRole, useSession } from '../session';
import { cx, fmtDateTime, fmtNumber, fmtRelative, heuristicTone, initials, text } from '../format';
import { Icon } from '../components/Icons';
import { DataValue, JsonBlock } from '../components/DataValue';
import {
  AccessNotice,
  CapabilityNotice,
  Card,
  CopyButton,
  EmptyState,
  ErrorState,
  InlineAlert,
  PageHeader,
  Pill,
  SkeletonRows,
} from '../components/ui';

const PAGE_SIZE = 50;

export function AuditPage() {
  const { user } = useSession();
  if (!isAdminRole(user.role)) {
    return (
      <div className="audit-page">
        <PageHeader eyebrow="" title="Audit Log" description="Privileged action history, newest first." />
        <AccessNotice required="owner or admin">
          The audit log records privileged actions across the suite and is limited to owner and admin roles.
        </AccessNotice>
      </div>
    );
  }
  return <AuditView />;
}

function AuditView() {
  const [query, setQuery] = useState('');
  const debouncedQuery = useDebounced(query.trim(), 320);
  const [actor, setActor] = useState('');
  const debouncedActor = useDebounced(actor.trim(), 320);
  const [action, setAction] = useState('');
  const debouncedAction = useDebounced(action.trim(), 320);
  const [limit, setLimit] = useState(100);
  const [page, setPage] = useState(0);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());

  const state = useAsync<AuditEntry[]>(async (signal) => {
    const params = new URLSearchParams();
    params.set('limit', String(limit));
    if (debouncedActor) params.set('actor', debouncedActor);
    if (debouncedAction) params.set('action', debouncedAction);
    if (debouncedQuery) params.set('q', debouncedQuery);
    const raw = await api<unknown>(`/api/audit?${params.toString()}`, { signal });
    const obj = raw && typeof raw === 'object' && !Array.isArray(raw) ? (raw as { entries?: unknown }) : {};
    const list = normalizeAuditEntries(Array.isArray(raw) ? raw : obj.entries);
    return [...list].sort((a, b) => (b.ts_ms ?? 0) - (a.ts_ms ?? 0));
  }, [debouncedQuery, debouncedActor, debouncedAction, limit]);

  const entries = state.data ?? [];
  const filtersActive = Boolean(query || actor || action || limit !== 100);

  useEffect(() => {
    setPage(0);
  }, [debouncedQuery, debouncedActor, debouncedAction, limit]);

  const pages = Math.max(1, Math.ceil(entries.length / PAGE_SIZE));
  const currentPage = Math.min(page, pages - 1);
  const offset = currentPage * PAGE_SIZE;
  const pagedEntries = useMemo(() => entries.slice(offset, offset + PAGE_SIZE), [entries, offset]);

  const clearFilters = () => {
    setQuery('');
    setActor('');
    setAction('');
    setLimit(100);
    setPage(0);
  };

  const toggle = (key: string) => {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  return (
    <div className="audit-page">
      <PageHeader
        eyebrow=""
        title="Audit Log"
        description="Append-only history of privileged actions, newest first. Secrets are excluded by the backend before entries are returned."
        meta={
          <>
            {state.data ? (
              <span className="meta-stamp mono">
                {fmtNumber(entries.length, true)} loaded · limit {fmtNumber(limit, true)}
              </span>
            ) : null}
            {state.loading && state.data ? (
              <span className="meta-stamp">
                <span className="spinner spinner-inline" aria-hidden="true" /> refreshing…
              </span>
            ) : null}
          </>
        }
        actions={
          <button type="button" className="btn btn-sm" onClick={() => state.reload(true)} disabled={state.loading}>
            <Icon name="refresh" size={15} />
            {state.loading && state.data ? 'Refreshing…' : 'Refresh'}
          </button>
        }
      />

      <CapabilityNotice id="audit_log" />

      <Card flush>
        <div className="toolbar audit-toolbar">
          <div className="toolbar-group grow">
            <label className="sr-only" htmlFor="audit-q">
              Search audit entries
            </label>
            <div className="search-input search-input-lg">
              <Icon name="search" size={16} />
              <input
                id="audit-q"
                className="input"
                type="search"
                placeholder="Search action, target or detail…"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                autoComplete="off"
                spellCheck={false}
              />
              {query ? (
                <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label="Clear search">
                  <Icon name="close" size={13} />
                </button>
              ) : null}
            </div>
          </div>
          <div className="toolbar-group">
            <label className="toolbar-label" htmlFor="audit-actor">
              Actor
            </label>
            <input
              id="audit-actor"
              className="input input-sm toolbar-input"
              type="text"
              value={actor}
              onChange={(e) => setActor(e.target.value)}
              placeholder="username"
              autoComplete="off"
              spellCheck={false}
            />
          </div>
          <div className="toolbar-group">
            <label className="toolbar-label" htmlFor="audit-action">
              Action
            </label>
            <input
              id="audit-action"
              className="input input-sm toolbar-input"
              type="text"
              value={action}
              onChange={(e) => setAction(e.target.value)}
              placeholder="e.g. mail.send"
              autoComplete="off"
              spellCheck={false}
            />
          </div>
          <div className="toolbar-group">
            <label className="toolbar-label" htmlFor="audit-limit">
              Limit
            </label>
            <select id="audit-limit" className="select select-sm" value={limit} onChange={(e) => setLimit(Number(e.target.value))}>
              <option value={50}>50</option>
              <option value={100}>100</option>
              <option value={200}>200</option>
              <option value={500}>500</option>
              <option value={1000}>1000</option>
            </select>
          </div>
          {filtersActive ? (
            <button type="button" className="link-btn audit-clear" onClick={clearFilters}>
              Clear filters
            </button>
          ) : null}
        </div>

        {state.error && !state.data ? (
          <div className="pad">
            <ErrorState error={state.error} onRetry={() => state.reload(false)} title="Could not load the audit log" />
          </div>
        ) : state.loading && !state.data ? (
          <div className="pad">
            <SkeletonRows rows={10} />
          </div>
        ) : entries.length === 0 ? (
          <div className="pad">
            <EmptyState
              icon="scroll"
              title={filtersActive ? 'No audit entries match the current filters' : 'No audit entries yet'}
              hint={
                filtersActive
                  ? 'Try a broader search, clear the actor or action filter, or raise the entry limit.'
                  : 'Privileged actions such as mail sends, policy changes, dev edits and service controls will be recorded here.'
              }
              action={
                filtersActive ? (
                  <button type="button" className="btn btn-sm" onClick={clearFilters}>
                    Clear filters
                  </button>
                ) : undefined
              }
            />
          </div>
        ) : (
          <>
            {state.error ? (
              <div className="pad-x audit-inline-error">
                <InlineAlert tone="warn" compact>
                  Refresh failed — showing the last successful entries: {state.error.message}
                </InlineAlert>
              </div>
            ) : null}

            <div className="table-wrap audit-table-wrap">
              <table className="table table-hover audit-table">
                <thead>
                  <tr>
                    <th scope="col">Time</th>
                    <th scope="col">Actor</th>
                    <th scope="col">Action</th>
                    <th scope="col">Target</th>
                    <th scope="col">Result</th>
                    <th scope="col" className="col-expand">
                      <span className="sr-only">Detail</span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {pagedEntries.map((e, i) => {
                    const key = `${text(e.id)}-${offset + i}`;
                    const open = expanded.has(key);
                    return <AuditRowFragment key={key} entry={e} open={open} onToggle={() => toggle(key)} />;
                  })}
                </tbody>
              </table>
            </div>

            {entries.length > PAGE_SIZE ? (
              <div className="pagination audit-pager">
                <div className="pagination-info">
                  Showing{' '}
                  <strong>
                    {fmtNumber(offset + 1, true)}–{fmtNumber(Math.min(offset + PAGE_SIZE, entries.length), true)}
                  </strong>{' '}
                  of <strong>{fmtNumber(entries.length, true)}</strong> loaded entries
                </div>
                <div className="pagination-controls">
                  <button
                    type="button"
                    className="btn btn-sm btn-ghost btn-icon"
                    onClick={() => setPage(Math.max(0, currentPage - 1))}
                    disabled={currentPage <= 0}
                    aria-label="Previous page"
                  >
                    <Icon name="chevronLeft" size={16} />
                  </button>
                  <span className="pagination-page">
                    Page {currentPage + 1} of {pages}
                  </span>
                  <button
                    type="button"
                    className="btn btn-sm btn-ghost btn-icon"
                    onClick={() => setPage(Math.min(pages - 1, currentPage + 1))}
                    disabled={currentPage >= pages - 1}
                    aria-label="Next page"
                  >
                    <Icon name="chevronRight" size={16} />
                  </button>
                </div>
              </div>
            ) : null}

            <div className="table-note">
              <Icon name="info" size={14} />
              Newest first · append-only · requested with limit {fmtNumber(limit, true)}. When the loaded count equals the limit, older entries exist beyond it.
            </div>
          </>
        )}
      </Card>
    </div>
  );
}

function safeIso(ms: number): string | undefined {
  if (!Number.isFinite(ms)) return undefined;
  try {
    return new Date(ms).toISOString();
  } catch {
    return undefined;
  }
}

function AuditRowFragment({ entry: e, open, onToggle }: { entry: AuditEntry; open: boolean; onToggle: () => void }) {
  const target = text(e.target);
  const detail = e.detail;
  const entryId = text(e.id);
  const correlationId = text(e.correlation_id);
  const hasDetail = detail !== null && detail !== undefined && detail !== '' && !(typeof detail === 'string' && detail.trim() === '');
  const detailIsString = typeof detail === 'string';

  return (
    <>
      <tr className={cx('audit-row', open && 'is-expanded')} onClick={onToggle}>
        <td className="audit-col-time">
          <time className="audit-time mono" dateTime={safeIso(e.ts_ms)} title={fmtDateTime(e.ts_ms)}>
            {fmtDateTime(e.ts_ms)}
          </time>
          <div className="cell-sub">{fmtRelative(e.ts_ms)}</div>
        </td>
        <td className="audit-col-actor">
          <div className="audit-actor">
            <span className="audit-avatar" aria-hidden="true">
              {initials(e.actor || 'system')}
            </span>
            <span className="audit-actor-text">
              <span className="audit-actor-name">{e.actor || '—'}</span>
              <span className="audit-role">{e.role || '—'}</span>
            </span>
          </div>
        </td>
        <td className="audit-col-action">
          <code className="audit-action mono">{e.action || '—'}</code>
        </td>
        <td className="audit-col-target">
          <span className="audit-target" title={target || undefined}>
            {target || '—'}
          </span>
        </td>
        <td className="audit-col-result">
          <Pill tone={heuristicTone(e.result)} dot>
            {e.result || '—'}
          </Pill>
        </td>
        <td className="col-expand">
          <button
            type="button"
            className="icon-btn audit-expand"
            onClick={(ev) => {
              ev.stopPropagation();
              onToggle();
            }}
            aria-expanded={open}
            aria-label={open ? `Hide detail for entry ${entryId || 'unknown'}` : `Show detail for entry ${entryId || 'unknown'}`}
            title={open ? 'Hide entry detail' : 'Show entry detail'}
          >
            <Icon name={open ? 'chevronDown' : 'chevronRight'} size={16} />
          </button>
        </td>
      </tr>
      {open ? (
        <tr className="audit-detail-row">
          <td colSpan={6}>
            <div className="audit-detail">
              <div className="audit-detail-grid">
                <div>
                  <span className="detail-label">Entry</span>
                  <div className="audit-mono-copy">
                    <span className="mono">{entryId || '—'}</span>
                    {entryId ? <CopyButton value={entryId} label="entry ID" /> : null}
                  </div>
                </div>
                <div>
                  <span className="detail-label">Correlation ID</span>
                  <div className="audit-mono-copy break-all">
                    {correlationId ? (
                      <>
                        <span className="mono">{correlationId}</span>
                        <CopyButton value={correlationId} label="correlation ID" />
                      </>
                    ) : (
                      <span className="dv-empty">Not recorded</span>
                    )}
                  </div>
                </div>
                <div>
                  <span className="detail-label">Actor</span>
                  <div className="audit-detail-actor">
                    <span>{e.actor || '—'}</span>
                    <span className="audit-role">{e.role || '—'}</span>
                  </div>
                </div>
                <div>
                  <span className="detail-label">Timestamp</span>
                  <div className="mono audit-detail-time">
                    {fmtDateTime(e.ts_ms)}
                    <span className="audit-detail-rel"> · {fmtRelative(e.ts_ms)}</span>
                  </div>
                </div>
                <div className="audit-detail-target-cell">
                  <span className="detail-label">Target</span>
                  <div className="audit-mono-copy break-all">
                    <span className="mono">{target || '—'}</span>
                    {target ? <CopyButton value={target} label="target" /> : null}
                  </div>
                </div>
                <div>
                  <span className="detail-label">Result</span>
                  <div>
                    <Pill tone={heuristicTone(e.result)} dot>
                      {e.result || '—'}
                    </Pill>
                  </div>
                </div>
              </div>

              <div className="audit-detail-block">
                <div className="audit-detail-block-head">
                  <span className="detail-label">Recorded detail</span>
                  {hasDetail && detailIsString ? <CopyButton value={detail as string} label="entry detail" /> : null}
                </div>
                {hasDetail ? (
                  detailIsString ? (
                    <pre className="audit-detail-text">{detail as string}</pre>
                  ) : (
                    <div className="panel-inset">
                      <DataValue value={detail} empty="No detail recorded" />
                    </div>
                  )
                ) : (
                  <span className="dv-empty">No detail recorded for this entry.</span>
                )}
              </div>

              <details className="disclosure audit-json">
                <summary>Entry JSON</summary>
                <div className="audit-json-body">
                  <JsonBlock value={e} label="Audit entry" />
                </div>
              </details>
            </div>
          </td>
        </tr>
      ) : null}
    </>
  );
}

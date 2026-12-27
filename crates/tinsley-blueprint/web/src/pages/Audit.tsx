import { useState } from 'react';
import { api } from '../api';
import { useAsync, useDebounced } from '../hooks';
import { normalizeAuditEntries } from '../normalize';
import type { AuditEntry } from '../types';
import { isAdminRole, useSession } from '../session';
import { cx, fmtDateTime, fmtNumber, fmtRelative, heuristicTone, text } from '../format';
import { Icon } from '../components/Icons';
import { DataValue } from '../components/DataValue';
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

export function AuditPage() {
  const { user } = useSession();
  if (!isAdminRole(user.role)) {
    return (
      <>
        <PageHeader eyebrow="Operations" title="Audit Log" description="Privileged action history, newest first." />
        <AccessNotice required="owner or admin">
          The audit log records privileged actions across the suite and is limited to owner and admin roles.
        </AccessNotice>
      </>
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

  const clearFilters = () => {
    setQuery('');
    setActor('');
    setAction('');
    setLimit(100);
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
    <>
      <PageHeader
        eyebrow="Operations"
        title="Audit Log"
        description="Append-only record of every privileged action. Newest first. Secrets are excluded by the backend before entries are returned."
        meta={
          <>
            {state.data ? <span className="meta-stamp">{fmtNumber(entries.length, true)} entries loaded · limit {limit}</span> : null}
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
        <div className="toolbar">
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
            <input id="audit-actor" className="input input-sm toolbar-input mono" type="text" value={actor} onChange={(e) => setActor(e.target.value)} placeholder="username" autoComplete="off" spellCheck={false} />
          </div>
          <div className="toolbar-group">
            <label className="toolbar-label" htmlFor="audit-action">
              Action
            </label>
            <input id="audit-action" className="input input-sm toolbar-input mono" type="text" value={action} onChange={(e) => setAction(e.target.value)} placeholder="e.g. mail.send" autoComplete="off" spellCheck={false} />
          </div>
          <div className="toolbar-group">
            <label className="toolbar-label" htmlFor="audit-limit">
              Show
            </label>
            <select id="audit-limit" className="select select-sm" value={limit} onChange={(e) => setLimit(Number(e.target.value))}>
              <option value={50}>50</option>
              <option value={100}>100</option>
              <option value={200}>200</option>
              <option value={500}>500</option>
            </select>
          </div>
          {filtersActive ? (
            <button type="button" className="link-btn" onClick={clearFilters}>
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
              <div className="pad-x">
                <InlineAlert tone="warn" compact>
                  Refresh failed — showing the last successful entries: {state.error.message}
                </InlineAlert>
              </div>
            ) : null}
            <div className="table-wrap">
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
                  {entries.map((e, i) => {
                    const key = `${text(e.id)}-${i}`;
                    const open = expanded.has(key);
                    return (
                      <AuditRowFragment key={key} entry={e} open={open} onToggle={() => toggle(key)} />
                    );
                  })}
                </tbody>
              </table>
            </div>
            <div className="table-note">
              <Icon name="info" size={14} />
              Newest first · entries are returned by the backend and ordered by timestamp. Correlation IDs tie multi-step operations together.
            </div>
          </>
        )}
      </Card>
    </>
  );
}

function AuditRowFragment({ entry: e, open, onToggle }: { entry: AuditEntry; open: boolean; onToggle: () => void }) {
  const target = text(e.target);
  const detail = e.detail;
  const hasDetail = detail !== null && detail !== undefined && detail !== '' && !(typeof detail === 'string' && detail.trim() === '');
  return (
    <>
      <tr className={cx(open && 'is-expanded')}>
        <td className="nowrap">
          <time dateTime={new Date(e.ts_ms).toISOString()} title={fmtDateTime(e.ts_ms)}>
            {fmtDateTime(e.ts_ms)}
          </time>
          <div className="cell-sub">{fmtRelative(e.ts_ms)}</div>
        </td>
        <td>
          <span className="mono">{e.actor || '—'}</span>
          <div className="cell-sub">
            <Pill tone="muted">{e.role || '—'}</Pill>
          </div>
        </td>
        <td className="mono">{e.action || '—'}</td>
        <td>
          <span className="truncate-cell" title={target}>
            {target || '—'}
          </span>
        </td>
        <td>
          <Pill tone={heuristicTone(e.result)} dot>
            {e.result || '—'}
          </Pill>
        </td>
        <td className="col-expand">
          <button type="button" className="icon-btn" onClick={onToggle} aria-expanded={open} aria-label={open ? 'Hide entry detail' : 'Show entry detail'} title={open ? 'Hide detail' : 'Show detail'}>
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
                  <span className="mini-label">Entry</span>
                  <div className="mono">{text(e.id) || '—'}</div>
                </div>
                <div>
                  <span className="mini-label">Correlation ID</span>
                  <div className="mono break-all">
                    {text(e.correlation_id) ? (
                      <span className="hash-cell">
                        <span>{text(e.correlation_id)}</span>
                        <CopyButton value={text(e.correlation_id)} label="correlation ID" />
                      </span>
                    ) : (
                      '—'
                    )}
                  </div>
                </div>
                <div>
                  <span className="mini-label">Target</span>
                  <div className="mono break-all">{target || '—'}</div>
                </div>
                <div>
                  <span className="mini-label">Result</span>
                  <div>
                    <Pill tone={heuristicTone(e.result)} dot>
                      {e.result || '—'}
                    </Pill>
                  </div>
                </div>
              </div>
              <div>
                <span className="mini-label">Detail</span>
                <div className="panel-inset">
                  {hasDetail ? <DataValue value={detail} empty="No detail recorded" /> : <span className="dv-empty">No detail recorded for this entry.</span>}
                </div>
              </div>
            </div>
          </td>
        </tr>
      ) : null}
    </>
  );
}

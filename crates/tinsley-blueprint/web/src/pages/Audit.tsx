import { useEffect, useMemo, useState } from 'react';
import type { ReactNode } from 'react';
import { api } from '../api';
import { useAsync, useDebounced } from '../hooks';
import { normalizeAuditEntries } from '../normalize';
import type { AuditEntry } from '../types';
import { isAdminRole, useDatabaseMode, useSession } from '../session';
import { cx, fmtDateTime, fmtNumber, fmtRelative, heuristicTone, text } from '../format';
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

/* ------------------------------------------------------------------ */
/* Unambiguous ledger timestamps                                       */
/* Visible: clock with seconds, calendar date and browser timezone.    */
/* Title:   ISO instant + full local stamp + relative age.             */
/* ------------------------------------------------------------------ */

const STAMP_FMT = new Intl.DateTimeFormat('en-GB', {
  day: '2-digit',
  month: 'short',
  year: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hourCycle: 'h23',
  timeZoneName: 'shortOffset',
});

const DAY_FMT = new Intl.DateTimeFormat('en-GB', {
  weekday: 'short',
  day: '2-digit',
  month: 'short',
  year: 'numeric',
});

interface StampParts {
  time: string;
  date: string;
  zone: string;
  full: string;
}

function stampParts(ms: unknown): StampParts | null {
  if (typeof ms !== 'number' || !Number.isFinite(ms)) return null;
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return null;
  try {
    const parts = STAMP_FMT.formatToParts(d);
    const pick = (type: string) => parts.find((p) => p.type === type)?.value ?? '';
    const time = `${pick('hour')}:${pick('minute')}:${pick('second')}`;
    const date = `${pick('day')} ${pick('month')} ${pick('year')}`;
    const zone = pick('timeZoneName');
    return { time, date, zone, full: `${date} · ${time} ${zone}` };
  } catch {
    return null;
  }
}

function dayKey(ms: unknown): string {
  if (typeof ms !== 'number' || !Number.isFinite(ms)) return '';
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return '';
  return `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;
}

function dayLabel(ms: unknown): string {
  if (typeof ms !== 'number' || !Number.isFinite(ms)) return '';
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return '';
  try {
    return DAY_FMT.format(d);
  } catch {
    return '';
  }
}

function safeIso(ms: number): string | undefined {
  if (!Number.isFinite(ms)) return undefined;
  try {
    return new Date(ms).toISOString();
  } catch {
    return undefined;
  }
}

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
  const dbMode = useDatabaseMode();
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

  const zoneLabel = useMemo(() => {
    const newest = entries.find((e) => Number.isFinite(e.ts_ms));
    return stampParts(newest ? newest.ts_ms : Date.now())?.zone || 'local time';
  }, [entries]);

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

  /* Chronological ledger: entries stay newest-first and are separated by local day. */
  const rows: ReactNode[] = [];
  let activeDay = '';
  pagedEntries.forEach((e, i) => {
    const key = `${text(e.id)}-${offset + i}`;
    const dk = dayKey(e.ts_ms);
    if (dk && dk !== activeDay) {
      activeDay = dk;
      rows.push(
        <tr className="audit-day-row" key={`day-${dk}-${offset + i}`} aria-hidden="true">
          <td colSpan={6}>
            <span className="audit-day">
              <span className="audit-day-label">{dayLabel(e.ts_ms)}</span>
              <span className="audit-day-rule" />
            </span>
          </td>
        </tr>,
      );
    }
    rows.push(<AuditEntryRow key={key} entry={e} open={expanded.has(key)} onToggle={() => toggle(key)} />);
  });

  return (
    <div className="audit-page">
      <PageHeader
        eyebrow=""
        title="Audit Log"
        description={
          dbMode
            ? 'Append-only history of privileged actions, newest first. Database mode merges durable admin.audit_log rows with local Blueprint audit.jsonl; secrets are excluded by the backend before entries are returned.'
            : 'Append-only history of privileged actions, newest first. Secrets are excluded by the backend before entries are returned.'
        }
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

      <Card flush className="audit-card">
        <div className="audit-filterbar" role="search" aria-label="Filter audit entries">
          <div className="audit-field audit-field-search">
            <label className="audit-field-label" htmlFor="audit-q">
              Search
            </label>
            <div className="search-input">
              <Icon name="search" size={15} />
              <input
                id="audit-q"
                className="input input-sm"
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
          <div className="audit-field">
            <label className="audit-field-label" htmlFor="audit-actor">
              Actor
            </label>
            <input
              id="audit-actor"
              className="input input-sm mono"
              type="text"
              value={actor}
              onChange={(e) => setActor(e.target.value)}
              placeholder="username"
              autoComplete="off"
              spellCheck={false}
            />
          </div>
          <div className="audit-field">
            <label className="audit-field-label" htmlFor="audit-action">
              Action
            </label>
            <input
              id="audit-action"
              className="input input-sm mono"
              type="text"
              value={action}
              onChange={(e) => setAction(e.target.value)}
              placeholder="e.g. mail.send"
              autoComplete="off"
              spellCheck={false}
            />
          </div>
          <div className="audit-field audit-field-limit">
            <label className="audit-field-label" htmlFor="audit-limit">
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
            <button type="button" className="link-btn audit-filter-clear" onClick={clearFilters}>
              <Icon name="close" size={13} />
              Clear filters
            </button>
          ) : null}
        </div>

        {state.data ? (
          <div className="audit-context">
            <span className="audit-context-item">
              <Icon name="clock" size={13} />
              <span>
                Timestamps in browser local time (<span className="mono">{zoneLabel}</span>) with seconds
              </span>
            </span>
            {dbMode ? (
              <span className="audit-context-item">
                <Icon name="database" size={13} />
                <span>
                  Merged <span className="mono">admin.audit_log</span> + local audit
                </span>
              </span>
            ) : null}
            <span className="audit-context-item audit-context-end">Newest first</span>
          </div>
        ) : null}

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

            <div className="table-wrap audit-ledger-wrap">
              <table className="table table-hover audit-ledger">
                <colgroup>
                  <col className="audit-w-time" />
                  <col className="audit-w-actor" />
                  <col className="audit-w-action" />
                  <col />
                  <col className="audit-w-result" />
                  <col className="audit-w-toggle" />
                </colgroup>
                <thead>
                  <tr>
                    <th scope="col">Time</th>
                    <th scope="col">Actor</th>
                    <th scope="col">Action</th>
                    <th scope="col">Target</th>
                    <th scope="col">Result</th>
                    <th scope="col" className="audit-th-toggle">
                      <span className="sr-only">Detail</span>
                    </th>
                  </tr>
                </thead>
                <tbody>{rows}</tbody>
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

function ActionName({ action }: { action: string }) {
  const value = action || '';
  if (!value) return <>—</>;
  const parts = value.split('.');
  if (parts.length < 2) return <>{value}</>;
  return (
    <>
      {parts.map((part, i) => (
        <span key={`${part}-${i}`} className={cx('audit-action-seg', i < parts.length - 1 ? 'is-ns' : 'is-name')}>
          {part}
          {i < parts.length - 1 ? '.' : ''}
        </span>
      ))}
    </>
  );
}

function AuditEntryRow({ entry: e, open, onToggle }: { entry: AuditEntry; open: boolean; onToggle: () => void }) {
  const target = text(e.target);
  const detail = e.detail;
  const entryId = text(e.id);
  const correlationId = text(e.correlation_id);
  const hasDetail = detail !== null && detail !== undefined && detail !== '' && !(typeof detail === 'string' && detail.trim() === '');
  const detailIsString = typeof detail === 'string';

  const iso = safeIso(e.ts_ms);
  const stamp = stampParts(e.ts_ms);
  const relative = fmtRelative(e.ts_ms);
  const stampTitle = [iso, stamp ? stamp.full : fmtDateTime(e.ts_ms), relative && relative !== '—' ? relative : ''].filter(Boolean).join(' · ') || undefined;

  return (
    <>
      <tr className={cx('audit-row', open && 'is-expanded')} onClick={onToggle}>
        <td className="audit-cell-time">
          <time className="audit-stamp" dateTime={iso} title={stampTitle}>
            <span className="audit-stamp-clock mono">{stamp ? stamp.time : '—'}</span>
            <span className="audit-stamp-date mono">{stamp ? `${stamp.date} · ${stamp.zone}` : 'Time not recorded'}</span>
          </time>
        </td>
        <td className="audit-cell-actor" data-label="Actor">
          <span className="audit-actor mono" title={e.actor || undefined}>
            {e.actor || '—'}
          </span>
          <span className="audit-role" title={e.role || undefined}>
            {e.role || '—'}
          </span>
        </td>
        <td className="audit-cell-action" data-label="Action">
          <code className="audit-action mono">
            <ActionName action={e.action || ''} />
          </code>
        </td>
        <td className="audit-cell-target" data-label="Target">
          <span className="audit-target mono" title={target || undefined}>
            {target || '—'}
          </span>
        </td>
        <td className="audit-cell-result">
          <Pill tone={heuristicTone(e.result)} dot>
            {e.result || '—'}
          </Pill>
        </td>
        <td className="audit-cell-toggle">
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
            <div className="audit-folio">
              <div className="audit-folio-grid">
                <div className="audit-folio-item">
                  <span className="detail-label">Entry</span>
                  <div className="audit-mono-copy">
                    <span className="mono">{entryId || '—'}</span>
                    {entryId ? <CopyButton value={entryId} label="entry ID" /> : null}
                  </div>
                </div>
                <div className="audit-folio-item">
                  <span className="detail-label">Source</span>
                  <div className="audit-mono-copy">
                    <span className="mono">{e.source || 'blueprint local audit'}</span>
                  </div>
                </div>
                <div className="audit-folio-item">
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
                <div className="audit-folio-item">
                  <span className="detail-label">Timestamp</span>
                  <div className="audit-detail-time mono" title={stampTitle}>
                    {stamp ? stamp.full : fmtDateTime(e.ts_ms)}
                    <span className="audit-detail-rel"> · {relative}</span>
                  </div>
                </div>
                <div className="audit-folio-item">
                  <span className="detail-label">Actor</span>
                  <div className="audit-detail-actor">
                    <span className="mono">{e.actor || '—'}</span>
                    <span className="audit-role">{e.role || '—'}</span>
                  </div>
                </div>
                <div className="audit-folio-item">
                  <span className="detail-label">Target</span>
                  <div className="audit-mono-copy break-all">
                    <span className="mono">{target || '—'}</span>
                    {target ? <CopyButton value={target} label="target" /> : null}
                  </div>
                </div>
                <div className="audit-folio-item">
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

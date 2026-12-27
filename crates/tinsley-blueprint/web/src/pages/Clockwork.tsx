import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ApiError, api, downloadFromApi, toApiError } from '../api';
import { useAsync, useDebounced, useInterval } from '../hooks';
import { normalizeLogs, normalizeMonitorStatus } from '../normalize';
import { useCapability } from '../session';
import type { LogEntry, MonitorStatus } from '../types';
import { cx, fileStamp, fmtBytes, fmtClock, fmtDateTime, fmtDuration, fmtMemoryMb, fmtNumber, fmtPercent, fmtRelative, stripAnsi, titleCase } from '../format';
import type { Tone } from '../format';
import { Icon } from '../components/Icons';
import { useToast } from '../components/Toast';
import {
  CapabilityNotice,
  Card,
  EmptyState,
  ErrorState,
  InlineAlert,
  PageHeader,
  Pill,
  SkeletonRows,
  StatCard,
} from '../components/ui';

const LOG_BUFFER_CAP = 1000;

interface LogsState {
  entries: LogEntry[];
  total: number;
  truncated: boolean;
  capped: boolean;
  loading: boolean;
  error: ApiError | null;
  updatedAt: number | null;
}

function severityTone(severity: string): Tone {
  const s = severity.toLowerCase();
  if (s.includes('err') || s.includes('fatal') || s.includes('panic') || s.includes('crit')) return 'danger';
  if (s.includes('warn')) return 'warn';
  if (s.includes('info')) return 'info';
  if (s.includes('debug') || s.includes('trace')) return 'muted';
  if (s.includes('ok') || s.includes('success')) return 'ok';
  return 'muted';
}

/** Backend accepts exactly these four log services (api_monitor.rs). */
const LOG_SERVICES = ['server', 'gateway', 'recorder', 'blueprint'] as const;
/** Backend severities: error|warn|info|debug|trace. */
const SEVERITIES = ['error', 'warn', 'info', 'debug', 'trace'] as const;
const DATE_ONLY_RE = /^\d{4}-\d{2}-\d{2}$/;

/** File logs report a date-only string or null; blueprint logs report epoch ms. */
function displayLogTs(ts: unknown): string {
  if (typeof ts === 'string' && DATE_ONLY_RE.test(ts.trim())) return ts.trim();
  return fmtClock(ts);
}

export function ClockworkPage() {
  const toast = useToast();
  const { feature: monitorFeature, blocked: monitoringBlocked } = useCapability('monitoring');
  const [paused, setPaused] = useState(false);
  const [service, setService] = useState<string>('server');
  const [severity, setSeverity] = useState('');
  const [queryInput, setQueryInput] = useState('');
  const debouncedQuery = useDebounced(queryInput.trim(), 320);
  const [limit, setLimit] = useState(200);
  const [exporting, setExporting] = useState(false);
  const [seenSeverities, setSeenSeverities] = useState<string[]>([]);

  const status = useAsync<MonitorStatus>((signal) => api<unknown>('/api/monitor/status', { signal }).then(normalizeMonitorStatus), []);
  useInterval(() => status.reload(true), 5000, !paused);

  const logsPath = useMemo(() => {
    const params = new URLSearchParams();
    params.set('limit', String(limit));
    // service is REQUIRED by the backend; default is server (there is no "all").
    params.set('service', service || 'server');
    if (severity) params.set('severity', severity);
    if (debouncedQuery) params.set('q', debouncedQuery);
    return `/api/monitor/logs?${params.toString()}`;
  }, [service, severity, debouncedQuery, limit]);

  const [logs, setLogs] = useState<LogsState>({ entries: [], total: 0, truncated: false, capped: false, loading: true, error: null, updatedAt: null });
  const logSeq = useRef(0);

  const fetchLogs = useCallback(
    async (silent: boolean) => {
      const seq = ++logSeq.current;
      if (!silent) setLogs((s) => ({ ...s, loading: true, error: null }));
      try {
        const raw = await api<unknown>(logsPath);
        if (seq !== logSeq.current) return;
        const res = normalizeLogs(raw);
        const capped = res.entries.length > LOG_BUFFER_CAP;
        const entries = capped ? res.entries.slice(-LOG_BUFFER_CAP) : res.entries;
        setLogs({
          entries,
          total: res.total,
          truncated: res.truncated || capped,
          capped,
          loading: false,
          error: null,
          updatedAt: Date.now(),
        });
        if (entries.length > 0) {
          setSeenSeverities((prev) => {
            const set = new Set(prev);
            for (const e of entries) {
              const sv = e.severity.trim().toLowerCase();
              if (sv) set.add(sv);
            }
            return Array.from(set).sort();
          });
        }
      } catch (err) {
        if (seq !== logSeq.current) return;
        setLogs((s) => ({ ...s, loading: false, error: toApiError(err) }));
      }
    },
    [logsPath],
  );

  useEffect(() => {
    void fetchLogs(false);
  }, [fetchLogs]);

  useEffect(() => {
    if (paused) return;
    const id = window.setInterval(() => {
      if (!document.hidden) void fetchLogs(true);
    }, 3000);
    return () => window.clearInterval(id);
  }, [fetchLogs, paused]);

  const refreshAll = () => {
    void fetchLogs(false);
    status.reload(true);
  };

  const exportDiag = async () => {
    if (exporting) return;
    setExporting(true);
    try {
      await downloadFromApi(`/api/monitor/export?limit=${limit}`, `blueprint-clockwork-${fileStamp()}.json`);
      toast.push('Diagnostic export downloaded (bounded, redacted logs plus service posture).', 'ok', 'Export ready');
    } catch (err) {
      toast.push(toApiError(err).message, 'danger', 'Export failed');
    } finally {
      setExporting(false);
    }
  };

  const st = status.data;
  const system = st?.system;
  // status.logs reports server/recorder/gateway; blueprint is served from the in-memory ring.
  const serviceOptions = useMemo(() => {
    const set = new Set<string>(LOG_SERVICES);
    for (const key of Object.keys(st?.logs ?? {})) if (key) set.add(key);
    return Array.from(set);
  }, [st]);
  const severityOptions = useMemo(() => {
    const set = new Set<string>([...SEVERITIES, ...seenSeverities]);
    return Array.from(set);
  }, [seenSeverities]);
  const filtersActive = Boolean(service !== 'server' || severity || debouncedQuery || queryInput || limit !== 200);

  const clearFilters = () => {
    setService('server');
    setSeverity('');
    setQueryInput('');
    setLimit(200);
  };

  return (
    <>
      <PageHeader
        eyebrow="Operations"
        title="Clockwork"
        description="Supervised monitoring for the Blueprint control plane and the game services it watches, with a bounded, secret-redacted log tail."
        actions={
          <>
            {logs.updatedAt ? <span className="meta-stamp">Logs updated {fmtRelative(logs.updatedAt)}</span> : null}
            <button type="button" className={cx('btn btn-sm', paused && 'btn-active')} onClick={() => setPaused((p) => !p)} aria-pressed={paused}>
              <Icon name={paused ? 'play' : 'pause'} size={14} />
              {paused ? 'Resume polling' : 'Pause polling'}
            </button>
            <button type="button" className="btn btn-sm" onClick={refreshAll} disabled={logs.loading}>
              <Icon name="refresh" size={15} />
              Refresh
            </button>
            <button type="button" className="btn btn-sm btn-primary" onClick={() => void exportDiag()} disabled={exporting || monitoringBlocked}>
              {exporting ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="download" size={15} />}
              {exporting ? 'Exporting…' : 'Export diagnostics'}
            </button>
          </>
        }
      />

      <CapabilityNotice id="monitoring" />

      {monitoringBlocked ? (
        <InlineAlert tone="warn" icon="ban" compact title="Clockwork monitoring is unavailable in this build">
          {monitorFeature?.note || 'The backend reports monitoring as unavailable; log tail and diagnostic export are disabled.'}
        </InlineAlert>
      ) : null}

      {paused ? (
        <InlineAlert
          tone="gold"
          icon="pause"
          compact
          title="Polling paused"
          actions={
            <button type="button" className="btn btn-sm" onClick={() => setPaused(false)}>
              Resume
            </button>
          }
        >
          Auto-refresh for status and logs is paused. {logs.updatedAt ? `The table below shows the buffer captured at ${fmtClock(logs.updatedAt)}.` : ''} Manual refresh and
          filter changes still work.
        </InlineAlert>
      ) : null}

      <div className="stat-grid">
        <StatCard label="CPU" icon="cpu" unavailable={!st || system?.cpu_percent === null || system?.cpu_percent === undefined} value={st ? fmtPercent(system?.cpu_percent) : ''} sub="Sampled by the Blueprint process." />
        <StatCard label="Memory" icon="layers" unavailable={!st || system?.memory_mb === null || system?.memory_mb === undefined} value={st ? fmtMemoryMb(system?.memory_mb) : ''} sub="Resident memory of the monitored process." />
        <StatCard label="Process uptime" icon="clock" unavailable={!st || system?.process_uptime_s === null || system?.process_uptime_s === undefined} value={st ? fmtDuration(system?.process_uptime_s) : ''} sub={st ? `Status sampled ${fmtDateTime(st.updated_at_ms)}` : ''} />
        <div className="stat-card">
          <div className="stat-top">
            <span className="eyebrow">Log files</span>
            <span className="stat-icon">
              <Icon name="file" size={17} />
            </span>
          </div>
          {st && Object.keys(st.logs).length > 0 ? (
            <ul className="logsize-list">
              {Object.entries(st.logs).map(([name, size]) => (
                <li key={name}>
                  <span className="logsize-name">{titleCase(name)}</span>
                  <span className="mono logsize-value">{size === null || size === undefined ? 'Unavailable' : fmtBytes(size)}</span>
                </li>
              ))}
            </ul>
          ) : (
            <p className="muted-text small">{status.loading ? 'Loading log sizes…' : status.error ? 'Log sizes unavailable.' : 'No log files reported.'}</p>
          )}
        </div>
      </div>

      <Card
        eyebrow="Supervised processes"
        title="Service status"
        actions={st ? <span className="meta-stamp">Updated {fmtRelative(st.updated_at_ms)}</span> : null}
      >
        {status.loading && !st ? (
          <SkeletonRows rows={2} />
        ) : status.error && !st ? (
          <ErrorState error={status.error} onRetry={() => status.reload(false)} title="Could not load service status" />
        ) : st && st.services.length === 0 ? (
          <EmptyState compact icon="server" title="No services reported" hint="The monitor status endpoint returned an empty service list." />
        ) : st ? (
          <>
            {status.error ? (
              <InlineAlert tone="warn" compact>
                Status refresh failed — showing the last snapshot: {status.error.message}
              </InlineAlert>
            ) : null}
            <ul className="svc-strip">
              {st.services.map((s) => (
                <li className={cx('svc-strip-item', s.healthy ? 'is-ok' : 'is-bad')} key={s.id}>
                  <span className={cx('status-dot', s.healthy ? 'is-ok' : 'is-bad')} aria-hidden="true" />
                  <span className="svc-strip-main">
                    <span className="svc-strip-name">{s.label}</span>
                    <span className="svc-strip-meta mono">
                      {s.id}
                      {s.port !== null ? ` · :${s.port}` : ''}
                      {s.pid !== null ? ` · pid ${s.pid}` : ''}
                    </span>
                  </span>
                  <Pill tone={s.healthy ? 'ok' : 'danger'} dot>
                    {s.healthy ? 'Healthy' : 'Unhealthy'}
                  </Pill>
                </li>
              ))}
            </ul>
          </>
        ) : null}
      </Card>

      <Card
        eyebrow="Log tail"
        title="Live logs"
        flush
        actions={
          <span className="meta-stamp">
            {logs.loading ? (
              <>
                <span className="spinner spinner-inline" aria-hidden="true" /> loading…
              </>
            ) : logs.updatedAt ? (
              <>Buffer {fmtClock(logs.updatedAt)}</>
            ) : null}
          </span>
        }
      >
        <div className="toolbar log-toolbar">
          <label className="filter-select">
            <span className="sr-only">Service</span>
            <select className="select select-sm" value={service} onChange={(e) => setService(e.target.value)} aria-label="Log service">
              {serviceOptions.map((s) => (
                <option key={s} value={s}>
                  {s}
                </option>
              ))}
            </select>
          </label>
          <label className="filter-select">
            <span className="sr-only">Severity</span>
            <select className="select select-sm" value={severity} onChange={(e) => setSeverity(e.target.value)}>
              <option value="">All severities</option>
              {severityOptions.map((s) => (
                <option key={s} value={s}>
                  {s}
                </option>
              ))}
            </select>
          </label>
          <div className="search-input grow">
            <Icon name="search" size={15} />
            <input
              className="input input-sm"
              type="search"
              placeholder="Search log text…"
              aria-label="Search log text"
              value={queryInput}
              onChange={(e) => setQueryInput(e.target.value)}
              autoComplete="off"
              spellCheck={false}
            />
            {queryInput ? (
              <button type="button" className="search-clear" onClick={() => setQueryInput('')} aria-label="Clear log search">
                <Icon name="close" size={13} />
              </button>
            ) : null}
          </div>
          <label className="filter-select">
            <span className="sr-only">Tail size</span>
            <select className="select select-sm" value={limit} onChange={(e) => setLimit(Number(e.target.value))}>
              <option value={100}>Last 100 lines</option>
              <option value={200}>Last 200 lines</option>
              <option value={500}>Last 500 lines</option>
              <option value={1000}>Last 1,000 lines</option>
            </select>
          </label>
          {filtersActive ? (
            <button type="button" className="link-btn" onClick={clearFilters}>
              Clear filters
            </button>
          ) : null}
        </div>

        <div className="log-meta">
          <span>
            <strong className="mono">{fmtNumber(logs.entries.length, true)}</strong> lines shown · <strong className="mono">{fmtNumber(logs.total, true)}</strong> matched
            {logs.truncated ? (
              <Pill tone="warn" className="log-meta-pill">
                {logs.capped ? `Client buffer capped at ${fmtNumber(LOG_BUFFER_CAP, true)} lines` : 'Server-truncated tail'}
              </Pill>
            ) : null}
          </span>
          <span className="muted-text">Secrets are redacted by the backend before logs leave the server.</span>
        </div>

        {logs.error && logs.entries.length === 0 ? (
          <div className="pad">
            <ErrorState error={logs.error} onRetry={() => void fetchLogs(false)} title="Could not load logs" />
          </div>
        ) : logs.loading && logs.entries.length === 0 ? (
          <div className="pad">
            <SkeletonRows rows={8} />
          </div>
        ) : logs.entries.length === 0 ? (
          <div className="pad">
            <EmptyState
              icon="terminal"
              title="No log entries match the current filters"
              hint={filtersActive ? 'Widen the service, severity or search filters to see more lines.' : 'No log lines are available yet. New output appears here as the services write logs.'}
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
            {logs.error ? (
              <div className="pad-x">
                <InlineAlert tone="warn" compact>
                  Log refresh failed — showing the last buffer: {logs.error.message}
                </InlineAlert>
              </div>
            ) : null}
            <div className="log-console" role="log" aria-label="Log tail" tabIndex={0}>
              {logs.entries.map((e, i) => (
                <div className="log-line" key={i}>
                  <span className="log-time" title={e.ts !== null && e.ts !== undefined ? String(e.ts) : undefined}>
                    {displayLogTs(e.ts)}
                  </span>
                  <span className={cx('log-svc', `log-svc-${e.service.toLowerCase()}`)}>{e.service || '—'}</span>
                  <span className={cx('log-sev', `log-sev-${severityTone(e.severity)}`)}>{e.severity || '—'}</span>
                  <span className="log-text">{stripAnsi(e.line) || ' '}</span>
                </div>
              ))}
            </div>
          </>
        )}
      </Card>
    </>
  );
}

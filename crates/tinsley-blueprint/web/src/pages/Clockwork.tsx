import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ApiError, api, downloadFromApi, toApiError } from '../api';
import { copyText, useAsync, useDebounced, useInterval } from '../hooks';
import { normalizeLogs, normalizeMonitorHistory, normalizeMonitorStatus } from '../normalize';
import { useCapability } from '../session';
import type { LogEntry, MonitorHistory, MonitorHistorySample as HistorySample, MonitorStatus } from '../types';
import {
  cx,
  fileStamp,
  fmtBytes,
  fmtDuration,
  fmtMemoryMb,
  fmtRelative,
  stripAnsi,
  titleCase,
  toNum,
} from '../format';
import type { Tone } from '../format';
import { BrandEmblem } from '../components/Brand';
import { Icon } from '../components/Icons';
import type { IconName } from '../components/Icons';
import { useToast } from '../components/Toast';
import { CapabilityNotice, EmptyState, ErrorState, InlineAlert, PageHeader, Pill, SkeletonRows } from '../components/ui';

const LOG_BUFFER_CAP = 1000;
const HISTORY_MINUTES = 60;
const HISTORY_PATH = `/api/monitor/history?minutes=${HISTORY_MINUTES}`;

/* ------------------------------------------------------------------ */
/* Deterministic formatting (comma thousands, dot decimals, 24h clock) */
/* ------------------------------------------------------------------ */

const EN_INT = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 });
const EN_NUM = new Intl.NumberFormat('en-US', { maximumFractionDigits: 2 });
const EN_ONE = new Intl.NumberFormat('en-US', { maximumFractionDigits: 1 });

function fmtNumber(value: unknown, integer = false): string {
  const n = toNum(value);
  if (n === null) return '—';
  return integer ? EN_INT.format(n) : EN_NUM.format(n);
}

function fmtPercent(value: unknown): string {
  const n = toNum(value);
  if (n === null) return '—';
  return `${EN_ONE.format(Math.round(n * 10) / 10)}%`;
}

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

function clockHms(ms: unknown): string {
  const n = toNum(ms);
  if (n === null) return '--:--:--';
  const d = new Date(n);
  if (Number.isNaN(d.getTime())) return '--:--:--';
  return `${pad2(d.getHours())}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())}`;
}

function dateTimeLocal(ms: number): string {
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return '';
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())}`;
}

function formatCoverage(ms: number): string {
  if (ms < 1000) return '<1s';
  const s = Math.round(ms / 1000);
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  const sec = s % 60;
  if (m < 60) return sec ? `${m}m ${sec}s` : `${m}m`;
  const h = Math.floor(m / 60);
  const rem = m % 60;
  return rem ? `${h}h ${rem}m` : `${h}h`;
}

interface LogsState {
  entries: LogEntry[];
  total: number;
  truncated: boolean;
  capped: boolean;
  loading: boolean;
  error: ApiError | null;
  updatedAt: number | null;
}

/* ------------------------------------------------------------------ */
/* Monitor history — real samples only; missing values stay null       */
/* ------------------------------------------------------------------ */

type MetricKey =
  | 'cpu_percent'
  | 'memory_mb'
  | 'online_players'
  | 'gateway_latency_ms'
  | 'blueprint_memory_mb'
  | 'host_cpu_percent'
  | 'host_memory_used_mb';

interface MetricSpec {
  key: MetricKey;
  label: string;
  icon: IconName;
  tone: string;
  format: (value: number) => string;
  ceiling?: number;
}

const METRICS: MetricSpec[] = [
  { key: 'cpu_percent', label: 'Game server CPU', icon: 'cpu', tone: 'cpu', format: (v) => fmtPercent(v), ceiling: 100 },
  { key: 'memory_mb', label: 'Game server memory', icon: 'layers', tone: 'memory', format: (v) => fmtMemoryMb(v) },
  { key: 'blueprint_memory_mb', label: 'Blueprint process memory', icon: 'layers', tone: 'memory', format: (v) => fmtMemoryMb(v) },
  { key: 'host_cpu_percent', label: 'Host CPU', icon: 'cpu', tone: 'cpu', format: (v) => fmtPercent(v), ceiling: 100 },
  { key: 'host_memory_used_mb', label: 'Host memory used', icon: 'layers', tone: 'memory', format: (v) => fmtMemoryMb(v) },
  { key: 'online_players', label: 'Online players', icon: 'users', tone: 'players', format: (v) => fmtNumber(v, true) },
  { key: 'gateway_latency_ms', label: 'Gateway TCP probe', icon: 'activity', tone: 'latency', format: (v) => `${fmtNumber(v)} ms` },
];

interface MetricStats {
  count: number;
  min: number;
  max: number;
  avg: number;
  latest: number;
  latestTs: number;
  current: number | null;
}

function computeStats(samples: HistorySample[], key: MetricKey): MetricStats | null {
  let count = 0;
  let min = Infinity;
  let max = -Infinity;
  let sum = 0;
  let latest: number | null = null;
  let latestTs = 0;
  for (const s of samples) {
    const v = s[key];
    if (v === null || typeof v !== 'number' || !Number.isFinite(v)) continue;
    count += 1;
    sum += v;
    if (v < min) min = v;
    if (v > max) max = v;
    latest = v;
    latestTs = s.ts_ms;
  }
  if (count === 0 || latest === null) return null;
  const last = samples.length > 0 ? samples[samples.length - 1] : null;
  const lastValue = last ? last[key] : null;
  const current = typeof lastValue === 'number' && Number.isFinite(lastValue) ? lastValue : null;
  return { count, min, max, avg: sum / count, latest, latestTs, current };
}

function niceCeil(value: number): number {
  if (!Number.isFinite(value) || value <= 0) return 1;
  const exponent = Math.floor(Math.log10(value));
  const base = Math.pow(10, exponent);
  const fraction = value / base;
  const nice = fraction <= 1 ? 1 : fraction <= 2 ? 2 : fraction <= 5 ? 5 : 10;
  return nice * base;
}

const CHART_W = 600;
const CHART_H = 150;
const CHART_PAD_TOP = 10;
const CHART_PAD_BOTTOM = 6;

function MetricChart({
  samples,
  spec,
  stats,
  intervalSeconds,
}: {
  samples: HistorySample[];
  spec: MetricSpec;
  stats: MetricStats | null;
  intervalSeconds: number | null;
}) {
  if (!stats || stats.count < 2) {
    return (
      <div className="cw-chart-empty">
        <Icon name="activity" size={18} />
        <strong>Collecting samples…</strong>
        <span>
          {stats ? `1 of 2 recorded ${spec.label.toLowerCase()} samples so far.` : `No ${spec.label.toLowerCase()} samples recorded yet.`}
        </span>
      </div>
    );
  }

  const t0 = samples[0].ts_ms;
  const t1 = samples[samples.length - 1].ts_ms;
  const span = Math.max(1, t1 - t0);
  const maxV = spec.ceiling !== undefined ? Math.max(spec.ceiling, stats.max) : niceCeil(stats.max * 1.15 || 1);
  const plotH = CHART_H - CHART_PAD_TOP - CHART_PAD_BOTTOM;
  const x = (ts: number) => ((ts - t0) / span) * CHART_W;
  const y = (v: number) => CHART_PAD_TOP + (1 - Math.min(1, Math.max(0, v / maxV))) * plotH;
  const flat = stats.min === stats.max;

  // Null measurements (and missing sample periods wider than the recording
  // interval) break the line into separate segments so gaps stay honest.
  const segments: { x: number; y: number }[][] = [];
  let current: { x: number; y: number }[] = [];
  let previousTs: number | null = null;
  const maxGapMs = intervalSeconds !== null && intervalSeconds > 0 ? intervalSeconds * 1000 * 3 : null;
  for (const s of samples) {
    const v = s[spec.key];
    const missingPeriod = maxGapMs !== null && previousTs !== null && s.ts_ms - previousTs > maxGapMs;
    if (missingPeriod && current.length > 0) {
      segments.push(current);
      current = [];
    }
    previousTs = s.ts_ms;
    if (v === null || !Number.isFinite(v)) {
      if (current.length > 0) {
        segments.push(current);
        current = [];
      }
      continue;
    }
    current.push({ x: x(s.ts_ms), y: y(v) });
  }
  if (current.length > 0) segments.push(current);

  const linePath = (pts: { x: number; y: number }[]) =>
    pts.map((p, i) => `${i === 0 ? 'M' : 'L'}${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join(' ');
  const areaPath = (pts: { x: number; y: number }[]) => {
    if (pts.length < 2) return '';
    const baseY = CHART_H - CHART_PAD_BOTTOM;
    return `${linePath(pts)} L${pts[pts.length - 1].x.toFixed(1)} ${baseY} L${pts[0].x.toFixed(1)} ${baseY} Z`;
  };

  return (
    <>
      <div className="cw-chart-body">
        <div className="cw-chart-plot">
          <div className="cw-chart-scale" aria-hidden="true">
            <span className="mono">{spec.format(maxV)}</span>
            <span className="mono">{spec.format(maxV / 2)}</span>
            <span className="mono">{spec.format(0)}</span>
          </div>
          <svg
            className="cw-chart"
            viewBox={`0 0 ${CHART_W} ${CHART_H}`}
            preserveAspectRatio="none"
            role="img"
            aria-label={`${spec.label}. Latest ${spec.format(stats.latest)}, minimum ${spec.format(stats.min)}, maximum ${spec.format(stats.max)} across ${stats.count} recorded samples from ${clockHms(t0)} to ${clockHms(t1)}.`}
          >
            <g aria-hidden="true">
              {[0, 0.25, 0.5, 0.75].map((f) => {
                const gy = CHART_PAD_TOP + (1 - f) * plotH;
                return (
                  <line
                    key={f}
                    className={cx('cw-grid-line', f === 0 && 'is-baseline')}
                    x1={0}
                    x2={CHART_W}
                    y1={gy}
                    y2={gy}
                    vectorEffect="non-scaling-stroke"
                  />
                );
              })}
              {[0.25, 0.5, 0.75].map((f) => (
                <line
                  key={`v-${f}`}
                  className="cw-grid-v"
                  x1={CHART_W * f}
                  x2={CHART_W * f}
                  y1={CHART_PAD_TOP}
                  y2={CHART_H - CHART_PAD_BOTTOM}
                  vectorEffect="non-scaling-stroke"
                />
              ))}
            </g>
            {segments.map((pts, i) =>
              pts.length >= 2 ? (
                <g key={i}>
                  <path className="cw-area" d={areaPath(pts)} />
                  <path
                    className={cx('cw-line', flat && 'is-flat')}
                    d={linePath(pts)}
                    vectorEffect="non-scaling-stroke"
                  />
                </g>
              ) : (
                <line
                  key={i}
                  className={cx('cw-line', flat && 'is-flat')}
                  x1={Math.max(0, pts[0].x - 1.5)}
                  x2={Math.min(CHART_W, pts[0].x + 1.5)}
                  y1={pts[0].y}
                  y2={pts[0].y}
                  vectorEffect="non-scaling-stroke"
                />
              ),
            )}
          </svg>
        </div>
        <div className="cw-chart-axis" aria-hidden="true">
          <span className="mono">{clockHms(t0)}</span>
          <span>{flat ? `${samples.length} samples · flat at ${spec.format(stats.latest)}` : `${samples.length} samples in window`}</span>
          <span className="mono">{clockHms(t1)}</span>
        </div>
      </div>
      <div className="cw-metric-foot">
        <span>
          Min <b>{spec.format(stats.min)}</b>
        </span>
        <span>
          Avg <b>{spec.format(stats.avg)}</b>
        </span>
        <span>
          Max <b>{spec.format(stats.max)}</b>
        </span>
      </div>
    </>
  );
}

function MetricPanel({ samples, spec, intervalSeconds }: { samples: HistorySample[]; spec: MetricSpec; intervalSeconds: number | null }) {
  const stats = computeStats(samples, spec.key);
  return (
    <article className={cx('cw-metric', `tone-${spec.tone}`)}>
      <header className="cw-metric-head">
        <div className="cw-metric-title">
          <Icon name={spec.icon} size={14} />
          <h3>{spec.label}</h3>
        </div>
        <div className="cw-metric-now">
          <span className={cx('cw-metric-value', stats && stats.current === null && 'is-unavailable')}>
            {stats ? (stats.current === null ? 'Unavailable now' : spec.format(stats.current)) : '—'}
          </span>
          <span className="cw-metric-cap" title={stats ? `Last valid measurement at ${clockHms(stats.latestTs)}` : undefined}>
            {stats
              ? stats.current === null
                ? `Last valid ${spec.format(stats.latest)} · ${clockHms(stats.latestTs)}`
                : 'Current sample'
              : 'No sample yet'}
          </span>
        </div>
      </header>
      <MetricChart samples={samples} spec={spec} stats={stats} intervalSeconds={intervalSeconds} />
    </article>
  );
}

/* ------------------------------------------------------------------ */
/* Log helpers                                                         */
/* ------------------------------------------------------------------ */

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
const LEADING_ISO_RE = /^\[?(\d{4}-\d{2}-\d{2})[T ](\d{2}:\d{2}:\d{2})(?:[.,](\d{1,9}))?(Z|[+-]\d{2}:?\d{2})?/;
const LEADING_TIME_RE = /^\[?(\d{2}:\d{2}:\d{2})(?:[.,](\d{1,9}))?/;

interface ParsedLogTime {
  time: string;
  full: string | null;
}

function tsValueToMs(value: string): number | null {
  if (/^-?\d+(\.\d+)?$/.test(value)) {
    const n = Number(value);
    if (!Number.isFinite(n)) return null;
    return n < 1e11 ? n * 1000 : n;
  }
  const parsed = Date.parse(value);
  return Number.isNaN(parsed) ? null : parsed;
}

/**
 * File logs report a date-only string (or null) while blueprint logs report epoch
 * ms. When no clock time is structured, read the leading timestamp from the line.
 * Only returns the placeholder when no time exists in either source.
 */
function parseLogTime(ts: unknown, line: string): ParsedLogTime {
  const clean = stripAnsi(line).trimStart();
  const isoMatch = clean.match(LEADING_ISO_RE);

  if (typeof ts === 'number' && Number.isFinite(ts)) {
    const ms = ts < 1e11 ? ts * 1000 : ts;
    return { time: clockHms(ms), full: dateTimeLocal(ms) };
  }

  if (typeof ts === 'string') {
    const trimmed = ts.trim();
    if (trimmed && !DATE_ONLY_RE.test(trimmed)) {
      const ms = tsValueToMs(trimmed);
      if (ms !== null) return { time: clockHms(ms), full: dateTimeLocal(ms) };
    }
  }

  if (isoMatch) {
    const date = isoMatch[1];
    const time = isoMatch[2];
    const frac = isoMatch[3] ? `.${isoMatch[3]}` : '';
    const zone = isoMatch[4] ?? '';
    if (zone) {
      const ms = Date.parse(`${date}T${time}${frac}${zone}`);
      if (!Number.isNaN(ms)) {
        return { time: clockHms(ms), full: dateTimeLocal(ms) };
      }
    }
    return { time, full: `${date} ${time}${frac}${zone}` };
  }

  if (LEADING_TIME_RE.test(clean)) {
    const match = clean.match(LEADING_TIME_RE);
    if (match) {
      const time = match[1];
      const frac = match[2] ? `.${match[2]}` : '';
      const datePrefix = typeof ts === 'string' && DATE_ONLY_RE.test(ts.trim()) ? ts.trim() : null;
      return { time, full: datePrefix ? `${datePrefix} ${time}${frac}` : `${time}${frac}` };
    }
  }

  if (typeof ts === 'string' && DATE_ONLY_RE.test(ts.trim())) {
    return { time: '--:--:--', full: ts.trim() };
  }
  if (typeof ts === 'string' && ts.trim()) {
    return { time: '--:--:--', full: ts.trim() };
  }
  if (typeof ts === 'number' && Number.isFinite(ts)) {
    const ms = ts < 1e11 ? ts * 1000 : ts;
    return { time: clockHms(ms), full: dateTimeLocal(ms) };
  }
  return { time: '--:--:--', full: null };
}

const LONG_LINE_LIMIT = 220;
const LONG_HEX_RE = /(?:[0-9a-fA-F]{2}){60,}/;

function isLongLogLine(line: string): boolean {
  return line.length > LONG_LINE_LIMIT || LONG_HEX_RE.test(line);
}

const LogRow = memo(
  function LogRow({ entry }: { entry: LogEntry }) {
    const [expanded, setExpanded] = useState(false);
    const [copied, setCopied] = useState(false);
    const copyTimer = useRef<number | null>(null);
    useEffect(
      () => () => {
        if (copyTimer.current) window.clearTimeout(copyTimer.current);
      },
      [],
    );
    const content = stripAnsi(entry.line) || ' ';
    const collapsible = isLongLogLine(entry.line);
    const parsed = parseLogTime(entry.ts, entry.line);
    const tone = severityTone(entry.severity);
    const onCopy = async () => {
      const ok = await copyText(content);
      if (!ok) return;
      setCopied(true);
      if (copyTimer.current) window.clearTimeout(copyTimer.current);
      copyTimer.current = window.setTimeout(() => setCopied(false), 1500);
    };
    return (
      <div className={cx('cw-log-line', `sev-${tone}`, collapsible && !expanded && 'is-collapsed')}>
        <span className="cw-log-time" title={parsed.full ?? undefined}>
          {parsed.time}
        </span>
        <span className={cx('cw-log-svc', `is-${entry.service.toLowerCase()}`)}>{entry.service || '—'}</span>
        <span className={cx('cw-log-sev', `is-${tone}`)}>{entry.severity || '—'}</span>
        <span className="cw-log-msg">
          <span className={cx('cw-log-text', collapsible && !expanded && 'is-clamped')}>{content}</span>
          {collapsible ? (
            <span className="cw-log-actions">
              <button type="button" className="cw-log-act" onClick={() => setExpanded((v) => !v)} aria-expanded={expanded}>
                {expanded ? 'Collapse' : `Expand (${fmtNumber(content.length)} chars)`}
              </button>
              <button type="button" className="cw-log-act" onClick={() => void onCopy()} title="Copy full message">
                <Icon name={copied ? 'check' : 'copy'} size={12} />
                {copied ? 'Copied' : 'Copy'}
              </button>
            </span>
          ) : null}
        </span>
      </div>
    );
  },
  (a, b) =>
    a.entry.ts === b.entry.ts &&
    a.entry.service === b.entry.service &&
    a.entry.severity === b.entry.severity &&
    a.entry.line === b.entry.line,
);

/* ------------------------------------------------------------------ */
/* Page                                                               */
/* ------------------------------------------------------------------ */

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

  const history = useAsync<MonitorHistory>((signal) => api<unknown>(HISTORY_PATH, { signal }).then(normalizeMonitorHistory), []);
  useInterval(() => history.reload(true), 15000, !paused);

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
    history.reload(true);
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
  const services = st?.services ?? [];
  const healthyCount = services.filter((s) => s.healthy).length;
  const historyData = history.data;
  const historySamples = historyData?.samples ?? [];
  const intervalSeconds = historyData?.interval_seconds ?? null;
  const historyNotes = historyData?.notes ?? [];
  const sampleSpanMs =
    historySamples.length >= 2 ? historySamples[historySamples.length - 1].ts_ms - historySamples[0].ts_ms : 0;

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

  const bandTone = monitoringBlocked ? 'is-warn' : !st ? 'is-idle' : services.length > 0 && healthyCount < services.length ? 'is-warn' : 'is-ok';
  const bandTitle = monitoringBlocked
    ? 'Monitoring unavailable'
    : !st
      ? 'Reading control plane status…'
      : services.length === 0
        ? 'Supervisor reported no services'
        : `${healthyCount} of ${services.length} services healthy`;

  const uptimeValue = st
    ? system?.process_uptime_s !== null && system?.process_uptime_s !== undefined
      ? fmtDuration(system.process_uptime_s)
      : '—'
    : '…';
  const sampleValue = historyData ? fmtNumber(historySamples.length, true) : '…';
  const sampleSub = historyData
    ? historySamples.length >= 2
      ? `${formatCoverage(sampleSpanMs)} covered${intervalSeconds !== null ? ` · ${fmtNumber(intervalSeconds)} s interval` : ''}`
      : 'Collecting samples'
    : 'Loading samples';
  const retentionValue =
    historyData?.retention_minutes !== null && historyData?.retention_minutes !== undefined
      ? `${fmtNumber(historyData.retention_minutes)} min`
      : '—';

  return (
    <div className="clockwork-page">
      <PageHeader
        eyebrow={undefined}
        title="Clockwork"
        description="Live telemetry, service health and a bounded, redacted log tail for the control plane and the game services it watches."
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
          Auto-refresh for status, history and logs is paused. {logs.updatedAt ? `The log tail shows the buffer captured at ${clockHms(logs.updatedAt)}.` : ''} Manual refresh and filter
          changes still work.
        </InlineAlert>
      ) : null}

      <section className={cx('wops-console', bandTone)} aria-label="Control plane summary">
        <div className="wops-console-main">
          <span className="wops-console-mark" aria-hidden="true">
            <BrandEmblem size={40} />
          </span>
          <div className="wops-console-text">
            <div className="wops-console-kicker">
              <span className={cx('wops-lamp', bandTone)} aria-hidden="true" />
              <span>Monitor status</span>
              <span className="wops-console-stamp">{st ? `STATUS ${clockHms(st.updated_at_ms)}` : 'STATUS —'}</span>
            </div>
            <h2 className="wops-console-title">{bandTitle}</h2>
            <p className="wops-console-sub">
              {monitoringBlocked
                ? monitorFeature?.note || 'Monitoring is disabled by the backend capability report.'
                : st
                  ? `Blueprint control plane · status refreshed ${fmtRelative(st.updated_at_ms)}`
                  : 'Loading the supervisor snapshot.'}
            </p>
          </div>
        </div>
        <div className="wops-readouts">
          <div className="wops-readout">
            <span className="wops-readout-label">Uptime</span>
            <span className="wops-readout-value">{uptimeValue}</span>
            <span className="wops-readout-sub">Game server process</span>
          </div>
          <div className="wops-readout">
            <span className="wops-readout-label">Samples</span>
            <span className="wops-readout-value">{sampleValue}</span>
            <span className="wops-readout-sub">{sampleSub}</span>
          </div>
          <div className="wops-readout">
            <span className="wops-readout-label">Retention</span>
            <span className="wops-readout-value">{retentionValue}</span>
            <span className="wops-readout-sub">History window kept by the backend</span>
          </div>
          <div className={cx('wops-readout', paused && 'is-warn')}>
            <span className="wops-readout-label">Polling</span>
            <span className="wops-readout-value">{paused ? 'Paused' : 'Active'}</span>
            <span className="wops-readout-sub">{paused ? 'Auto-refresh paused' : 'Status 5 s · History 15 s · Logs 3 s'}</span>
          </div>
        </div>
      </section>

      <section className="wops-section" aria-labelledby="clockwork-services-heading">
        <div className="wops-section-head">
          <div className="wops-section-title">
            <span className="wops-section-index mono">01</span>
            <h2 id="clockwork-services-heading">Service status</h2>
          </div>
          <div className="wops-section-meta">
            {st ? <span>Updated {fmtRelative(st.updated_at_ms)}</span> : <span>Awaiting snapshot</span>}
            <span>
              <span className="mono">{fmtNumber(healthyCount, true)}</span> / <span className="mono">{fmtNumber(services.length, true)}</span> healthy
            </span>
          </div>
        </div>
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
            <div className="cw-rack">
              <div className="cw-rack-head" aria-hidden="true">
                <span>Ch</span>
                <span>Service</span>
                <span>Endpoint</span>
                <span>State</span>
              </div>
              <ul className="cw-rack-list">
                {st.services.map((s, i) => (
                  <li className={cx('cw-rack-row', s.healthy ? 'is-ok' : 'is-bad')} key={s.id}>
                    <span className="cw-rack-ch mono">{String(i + 1).padStart(2, '0')}</span>
                    <span className="cw-rack-main">
                      <span className="cw-rack-name">{s.label}</span>
                      <span className="cw-rack-id mono">{s.id}</span>
                    </span>
                    <span className="cw-rack-endpoint mono">
                      {s.port !== null ? `:${s.port}` : 'port —'}
                      {s.pid !== null ? ` · pid ${s.pid}` : ' · pid —'}
                      {s.ownership ? ` · ${s.ownership}` : ''}
                    </span>
                    <span className="cw-rack-state">
                      <span className={cx('wops-lamp', s.healthy ? 'is-ok' : 'is-bad')} aria-hidden="true" />
                      {s.healthy ? 'Healthy' : 'Unhealthy'}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          </>
        ) : null}
      </section>

      <section className="wops-section" aria-labelledby="clockwork-telemetry-heading">
        <div className="wops-section-head">
          <div className="wops-section-title">
            <span className="wops-section-index mono">02</span>
            <h2 id="clockwork-telemetry-heading">Telemetry</h2>
          </div>
          <div className="wops-section-meta">
            <span>
              Last {HISTORY_MINUTES} min requested ·{' '}
              {historyData
                ? historySamples.length >= 2
                  ? `${fmtNumber(historySamples.length, true)} samples covering ${formatCoverage(sampleSpanMs)}`
                  : `${fmtNumber(historySamples.length, true)} sample${historySamples.length === 1 ? '' : 's'} · collecting`
                : 'loading samples'}
            </span>
            {intervalSeconds !== null ? <span>{fmtNumber(intervalSeconds)} s interval</span> : null}
            {historyData?.generated_at_ms ? <span>Generated {clockHms(historyData.generated_at_ms)}</span> : null}
            {historyNotes.length > 0 ? (
              <details className="wops-details cw-notes">
                <summary>Sampling notes</summary>
                <ul>
                  {historyNotes.map((n, i) => (
                    <li key={i}>{n}</li>
                  ))}
                </ul>
              </details>
            ) : null}
          </div>
        </div>

        {history.error && historyData ? (
          <InlineAlert tone="warn" compact>
            History refresh failed — showing the last recorded samples: {history.error.message}
          </InlineAlert>
        ) : null}

        {history.loading && !historyData ? (
          <SkeletonRows rows={4} />
        ) : history.error && !historyData ? (
          <div className="cw-chart-empty cw-chart-empty-wide">
            <Icon name="activity" size={20} />
            <strong>Collecting samples…</strong>
            <span>Historical telemetry could not be loaded: {history.error.message}</span>
            <button type="button" className="btn btn-sm" onClick={() => history.reload(false)}>
              <Icon name="refresh" size={14} />
              Retry
            </button>
          </div>
        ) : historySamples.length < 2 ? (
          <div className="cw-chart-empty cw-chart-empty-wide">
            <Icon name="activity" size={20} />
            <strong>Collecting samples…</strong>
            <span>
              {intervalSeconds !== null
                ? `Blueprint records one sample every ${fmtNumber(intervalSeconds)} seconds. Charts appear once at least two real samples exist (${historySamples.length} so far).`
                : `Charts appear once at least two real samples exist (${historySamples.length} so far). Missing measurements are never filled in.`}
            </span>
          </div>
        ) : (
          <>
            <div className="cw-chart-grid">
              {METRICS.map((spec) => (
                <MetricPanel key={spec.key} spec={spec} samples={historySamples} intervalSeconds={intervalSeconds} />
              ))}
            </div>
            <p className="wops-fine-note">
              <Icon name="info" size={13} />
              Null measurements and missing sample periods appear as gaps; points are only plotted from samples returned by the backend.
            </p>
          </>
        )}
      </section>

      <section className="wops-section" aria-labelledby="clockwork-logs-heading">
        <div className="wops-section-head">
          <div className="wops-section-title">
            <span className="wops-section-index mono">03</span>
            <h2 id="clockwork-logs-heading">Log tail</h2>
          </div>
          <div className="wops-section-meta">
            {logs.loading ? (
              <span>
                <span className="spinner spinner-inline" aria-hidden="true" /> loading…
              </span>
            ) : logs.updatedAt ? (
              <span>Buffer {clockHms(logs.updatedAt)}</span>
            ) : null}
            <span>3 s poll while visible</span>
          </div>
        </div>

        <div className="cw-log-shell">
          <div className="cw-log-filters">
            <label className="cw-field" htmlFor="clockwork-log-service">
              <span className="cw-field-label">Service</span>
              <select
                id="clockwork-log-service"
                className="select select-sm"
                value={service}
                onChange={(e) => setService(e.target.value)}
                aria-label="Log service"
              >
                {serviceOptions.map((s) => (
                  <option key={s} value={s}>
                    {s}
                  </option>
                ))}
              </select>
            </label>
            <label className="cw-field" htmlFor="clockwork-log-severity">
              <span className="cw-field-label">Severity</span>
              <select
                id="clockwork-log-severity"
                className="select select-sm"
                value={severity}
                onChange={(e) => setSeverity(e.target.value)}
              >
                <option value="">All severities</option>
                {severityOptions.map((s) => (
                  <option key={s} value={s}>
                    {s}
                  </option>
                ))}
              </select>
            </label>
            <div className="cw-field cw-field-grow">
              <label className="cw-field-label" htmlFor="clockwork-log-search">
                Search
              </label>
              <div className="search-input">
                <Icon name="search" size={15} />
                <input
                  id="clockwork-log-search"
                  className="input input-sm"
                  type="search"
                  placeholder="Filter log text…"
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
            </div>
            <label className="cw-field" htmlFor="clockwork-log-limit">
              <span className="cw-field-label">Tail</span>
              <select id="clockwork-log-limit" className="select select-sm" value={limit} onChange={(e) => setLimit(Number(e.target.value))}>
                <option value={100}>Last 100 lines</option>
                <option value={200}>Last 200 lines</option>
                <option value={500}>Last 500 lines</option>
                <option value={1000}>Last 1,000 lines</option>
              </select>
            </label>
            {filtersActive ? (
              <button type="button" className="link-btn cw-clear-btn" onClick={clearFilters}>
                Clear filters
              </button>
            ) : null}
          </div>

          <div className="cw-log-strip">
            <div className="cw-log-counts">
              <span>
                <strong className="mono">{fmtNumber(logs.entries.length, true)}</strong> lines shown
              </span>
              <span aria-hidden="true">·</span>
              <span>
                <strong className="mono">{fmtNumber(logs.total, true)}</strong> matched
              </span>
              {logs.truncated ? (
                <Pill tone="warn" className="log-meta-pill">
                  {logs.capped ? `Client buffer capped at ${fmtNumber(LOG_BUFFER_CAP, true)} lines` : 'Server-truncated tail'}
                </Pill>
              ) : null}
            </div>
            <div className="cw-log-strip-right">
              <span className="cw-log-redact">Secrets redacted by the backend before logs leave the server.</span>
              {st && Object.keys(st.logs).length > 0 ? (
                <details className="wops-details cw-logfiles">
                  <summary>Log files</summary>
                  <ul className="cw-logfiles-list">
                    {Object.entries(st.logs).map(([name, size]) => (
                      <li key={name}>
                        <span>{titleCase(name)}</span>
                        <span className="mono">{size === null || size === undefined ? 'Unavailable' : fmtBytes(size)}</span>
                      </li>
                    ))}
                  </ul>
                </details>
              ) : null}
            </div>
          </div>

          {logs.error && logs.entries.length === 0 ? (
            <div className="cw-pad">
              <ErrorState error={logs.error} onRetry={() => void fetchLogs(false)} title="Could not load logs" />
            </div>
          ) : logs.loading && logs.entries.length === 0 ? (
            <div className="cw-pad">
              <SkeletonRows rows={8} />
            </div>
          ) : logs.entries.length === 0 ? (
            <div className="cw-pad">
              <EmptyState
                icon="terminal"
                title="No log entries match the current filters"
                hint={
                  filtersActive
                    ? 'Widen the service, severity or search filters to see more lines.'
                    : 'No log lines are available yet. New output appears here as the services write logs.'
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
              {logs.error ? (
                <div className="cw-pad-x">
                  <InlineAlert tone="warn" compact>
                    Log refresh failed — showing the last buffer: {logs.error.message}
                  </InlineAlert>
                </div>
              ) : null}
              <div className="cw-log-console" role="log" aria-label="Log tail" aria-live="off" tabIndex={0}>
                <div className="cw-log-header" aria-hidden="true">
                  <span>Time</span>
                  <span>Service</span>
                  <span>Severity</span>
                  <span>Message</span>
                </div>
                {logs.entries.map((e, i) => (
                  <LogRow key={`${i}:${e.service}:${e.line.slice(0, 24)}:${e.line.length}`} entry={e} />
                ))}
              </div>
            </>
          )}
        </div>
      </section>
    </div>
  );
}

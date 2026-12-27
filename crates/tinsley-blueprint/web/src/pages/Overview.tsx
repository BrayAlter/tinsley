import { useMemo } from 'react';
import type { ReactNode } from 'react';
import { api } from '../api';
import { useAsync, useInterval } from '../hooks';
import { normalizeMonitorHistory, normalizeOverview } from '../normalize';
import type { AuditEntry, MonitorHistory, MonitorHistorySample, Overview, ServiceStatus } from '../types';
import { cx, fmtDuration, fmtRelative, heuristicTone, shortSha, text, toNum } from '../format';
import { Icon } from '../components/Icons';
import type { IconName } from '../components/Icons';
import { isAdminRole, useSession } from '../session';
import {
  CapabilityNotice,
  Card,
  EmptyState,
  ErrorState,
  InlineAlert,
  MonoValue,
  PageHeader,
  Pill,
  Skeleton,
} from '../components/ui';

/* Locale-stable formatting: comma thousands, dot decimals, 24-hour times. */
const NF_INT = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 });
const NF_DEC = new Intl.NumberFormat('en-US', { maximumFractionDigits: 2 });
const TIME24 = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false });
const TIME24_S = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false });
const DT24 = new Intl.DateTimeFormat('en-GB', { day: '2-digit', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit', hour12: false });

function fmtInt(value: unknown): string {
  const n = toNum(value);
  return n === null ? '—' : NF_INT.format(n);
}

function fmtPct(value: number): string {
  // Keep sub-1% values readable so the chart's plotted variation matches its range label.
  const digits = Math.abs(value) > 0 && Math.abs(value) < 1 ? 2 : 1;
  return `${new Intl.NumberFormat('en-US', { maximumFractionDigits: digits }).format(value)}%`;
}

function fmtMem(value: number): string {
  if (value >= 1024) {
    const gb = value / 1024;
    return `${new Intl.NumberFormat('en-US', { maximumFractionDigits: gb >= 10 ? 1 : 2 }).format(gb)} GB`;
  }
  return `${new Intl.NumberFormat('en-US', { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(value)} MB`;
}

function fmtMs(value: number): string {
  return `${NF_DEC.format(value)} ms`;
}

function fmtWindowMinutes(minutes: number): string {
  if (minutes > 0 && minutes % 60 === 0) return `${minutes / 60}h`;
  return `${minutes}m`;
}

function fmtTime(ts: number, withSeconds = false): string {
  try {
    return (withSeconds ? TIME24_S : TIME24).format(new Date(ts));
  } catch {
    return '—';
  }
}

function fmtDateTime24(ms: unknown): string {
  const n = toNum(ms);
  if (n === null) return '—';
  try {
    return DT24.format(new Date(n));
  } catch {
    return '—';
  }
}

/** Turns an epoch-suffixed backup filename into a readable label (full name stays in title/copy). */
function friendlyBackupName(raw: string): string {
  const base = (raw.split(/[\\/]/).pop() ?? raw).replace(/\.bak$/i, '');
  const cleaned = base
    .replace(/([._-])?\d{10,}(?=\.|$)/g, '')
    .replace(/[._-]?\d{4}[-_.]?\d{2}[-_.]?\d{2}(?:[-_.T]?\d{2}[-_:.]?\d{2}(?:[-_:.]?\d{2})?)?/g, '')
    .replace(/[._-]{2,}/g, '_')
    .replace(/^[._-]+|[._-]+$/g, '');
  const label = cleaned || base;
  return /backup/i.test(label) ? label : `${label} backup`;
}

const QUICK_LINKS: { href: string; label: string; icon: IconName }[] = [
  { href: '#/players', label: 'Players', icon: 'users' },
  { href: '#/sparrow', label: 'Sparrow Post', icon: 'send' },
  { href: '#/catalog', label: 'Game Catalog', icon: 'book' },
  { href: '#/rewards', label: 'Rewards & Economy', icon: 'sliders' },
  { href: '#/clockwork', label: 'Clockwork', icon: 'activity' },
  { href: '#/archive', label: 'Archive', icon: 'archive' },
  { href: '#/services', label: 'Services', icon: 'server' },
];

export function OverviewPage() {
  const { user } = useSession();
  const isAdmin = isAdminRole(user.role);
  const { data, error, loading, reload, loadedAt } = useAsync<Overview>(
    (signal) => api<Overview>('/api/overview', { signal }).then(normalizeOverview),
    [],
  );

  useInterval(() => reload(true), 20000);

  const refresh = () => reload(true);

  const header = (
    <PageHeader
      title="Overview"
      description="Live posture of the Blueprint control plane, the supervised game services and recent operator activity."
      actions={
        <>
          {loadedAt ? <span className="meta-stamp">Updated {fmtRelative(loadedAt)}</span> : null}
          <button type="button" className="btn btn-sm" onClick={refresh} disabled={loading}>
            <Icon name="refresh" size={15} />
            {loading && data ? 'Refreshing…' : 'Refresh'}
          </button>
        </>
      }
    />
  );

  if (loading && !data) {
    return (
      <>
        {header}
        <OverviewSkeleton />
      </>
    );
  }

  if (!data) {
    return (
      <>
        {header}
        <ErrorState error={error} onRetry={() => reload(false)} title="Could not load the command center" />
      </>
    );
  }

  const maintenance = data.maintenance;
  const healthy = healthyCount(data.services);
  const overall = overallPosture(data);
  const backupUnavailable = data.last_backup === null;

  return (
    <>
      {header}

      <CapabilityNotice id="overview" />

      {error ? (
        <div className="stack-sm">
          <InlineAlert
            tone="warn"
            title="Refresh failed — showing the last successful snapshot"
            actions={
              <button type="button" className="btn btn-sm" onClick={refresh}>
                Retry
              </button>
            }
          >
            {error.message}
          </InlineAlert>
        </div>
      ) : null}

      {maintenance.enabled ? (
        <div className="stack-sm">
          <InlineAlert tone="warn" title="Maintenance mode is enabled">
            {maintenance.message || 'The backend reports maintenance mode without a message.'}
          </InlineAlert>
        </div>
      ) : null}

      {/* Hero band: overall posture + key metrics. The persistent environment chip lives in the top bar. */}
      <section className={cx('ov-hero', `is-${overall.tone}`)} aria-label="Control plane posture">
        <div className="ov-hero-head">
          <div className="ov-hero-id">
            <span className={cx('ov-status', `is-${overall.tone}`)}>
              <span className="ov-status-dot" aria-hidden="true" />
              {overall.headline}
            </span>
            <p className="ov-hero-detail">{overall.detail}</p>
          </div>
          {maintenance.enabled ? (
            <div className="ov-hero-tags">
              <Pill tone="warn" dot>
                Maintenance on
              </Pill>
            </div>
          ) : null}
        </div>

        <div className="ov-metrics">
          <Metric
            icon="users"
            label="Online players"
            value={fmtInt(data.online_players)}
            unavailable={data.online_players === null}
            sub={
              <>
                Source: <span className="mono">{data.online_source || 'unknown'}</span>
              </>
            }
          />
          <Metric icon="user" label="Registered accounts" value={fmtInt(data.registered_accounts)} sub="Accounts in the local save registry" />
          <Metric
            icon="server"
            label="Services healthy"
            value={
              data.services.length === 0 ? (
                '—'
              ) : (
                <>
                  {healthy}
                  <span className="ov-metric-of"> / {data.services.length}</span>
                </>
              )
            }
            sub={
              data.services.length === 0
                ? 'No services reported'
                : healthy === data.services.length
                  ? 'All supervised processes healthy'
                  : `${data.services.length - healthy} need${data.services.length - healthy === 1 ? 's' : ''} attention`
            }
          />
          <Metric
            icon="clock"
            label="Blueprint control plane"
            value={fmtDuration(data.uptime.blueprint_seconds)}
            sub={
              data.uptime.gateway_seconds === null || data.uptime.gateway_seconds === undefined ? (
                <>
                  Game gateway process: <span className="unavailable-inline">Unavailable</span>
                </>
              ) : (
                <>Game gateway process: {fmtDuration(data.uptime.gateway_seconds)}</>
              )
            }
          />
          <Metric
            icon="cpu"
            label="Blueprint process"
            value={
              <span className="ov-dual">
                <span className="ov-dual-item">
                  <span className="ov-dual-label">CPU</span>
                  {data.cpu_percent === null ? <span className="stat-unavailable sm">Unavailable</span> : <span>{fmtPct(data.cpu_percent)}</span>}
                </span>
                <span className="ov-dual-item">
                  <span className="ov-dual-label">Memory</span>
                  {data.memory_mb === null ? <span className="stat-unavailable sm">Unavailable</span> : <span>{fmtMem(data.memory_mb)}</span>}
                </span>
              </span>
            }
            sub={data.availability.cpu_memory ? 'Sampled from the host by Blueprint' : 'Host metrics not exposed — never estimated'}
          />
        </div>

        <div className="ov-quick" role="navigation" aria-label="Quick links">
          <span className="ov-quick-label">Jump to</span>
          <div className="ov-quick-links">
            {QUICK_LINKS.map((l) => (
              <a className="ov-quick-link" href={l.href} key={l.href}>
                <Icon name={l.icon} size={14} />
                <span>{l.label}</span>
              </a>
            ))}
          </div>
        </div>
      </section>

      <TelemetrySection />

      <div className="grid grid-overview">
        <div className="stack">
          <Card
            title="Service health"
            actions={
              <>
                <span className="meta-stamp">
                  {healthy} of {data.services.length} healthy
                </span>
                <a className="btn btn-sm btn-ghost" href="#/services">
                  Manage services <Icon name="arrowRight" size={14} />
                </a>
              </>
            }
          >
            {data.services.length === 0 ? (
              <EmptyState compact icon="server" title="No services reported" hint="The backend returned an empty service list." />
            ) : (
              <ul className="svc-list">
                {data.services.map((svc) => (
                  <ServiceRow key={svc.id} svc={svc} />
                ))}
              </ul>
            )}
          </Card>
        </div>

        <div className="stack">
          <Card title="System status">
            <div className="sys-list">
              <StatusRow
                icon="activity"
                label="Recorder"
                value={
                  <Pill tone={data.recorder.healthy ? 'ok' : 'danger'} dot>
                    {data.recorder.healthy ? 'Healthy' : 'Unhealthy'}
                  </Pill>
                }
                sub={`${fmtInt(data.recorder.capture_files)} capture files`}
              />
              <StatusRow
                icon="archive"
                label="Last backup"
                value={
                  backupUnavailable ? (
                    <Pill tone="muted">Unavailable</Pill>
                  ) : data.last_backup ? (
                    <MonoValue value={data.last_backup.name} display={friendlyBackupName(data.last_backup.name)} copyLabel="backup filename" />
                  ) : null
                }
                sub={
                  backupUnavailable
                    ? data.availability.last_backup
                      ? 'No backup recorded.'
                      : 'Backup status is not exposed by this backend.'
                    : data.last_backup
                      ? `${fmtRelative(data.last_backup.created_at_ms)} · ${fmtDateTime24(data.last_backup.created_at_ms)}`
                      : undefined
                }
              />
              <StatusRow
                icon="alertTriangle"
                label="Maintenance"
                value={
                  <Pill tone={maintenance.enabled ? 'warn' : 'muted'} dot>
                    {maintenance.enabled ? 'Enabled' : 'Off'}
                  </Pill>
                }
                sub={maintenance.enabled ? maintenance.message || 'No maintenance message provided.' : 'Normal operation. No maintenance window is active.'}
              />
              <StatusRow
                icon="database"
                label="Dataset"
                value={
                  <span>
                    <span className="mono">{fmtInt(data.dataset.files)}</span> files · <span className="mono">{fmtInt(data.dataset.task_count)}</span> tasks
                  </span>
                }
                sub="Files and authored tasks the control plane reads."
              />
            </div>
            <a className="btn btn-sm btn-ghost card-link" href="#/archive">
              Open Archive <Icon name="arrowRight" size={14} />
            </a>
          </Card>

          <TechnicalDetails data={data} />
        </div>
      </div>

      <Card
        title="Recent audit"
        actions={
          isAdmin ? (
            <a className="btn btn-sm btn-ghost" href="#/audit">
              Open audit log <Icon name="arrowRight" size={14} />
            </a>
          ) : (
            <span className="meta-stamp">Owner / admin only</span>
          )
        }
        flush
      >
        {data.recent_audit.length === 0 ? (
          <div className="pad-x">
            <EmptyState
              compact
              icon="scroll"
              title="No recent audit entries"
              hint={isAdmin ? 'Privileged actions will appear here as they happen.' : 'The audit trail is available to owner and admin roles.'}
            />
          </div>
        ) : (
          <AuditMiniTable entries={data.recent_audit.slice(0, 8)} />
        )}
      </Card>
    </>
  );
}

/* ------------------------------------------------------------------ */
/* Posture                                                             */
/* ------------------------------------------------------------------ */

type PostureTone = 'ok' | 'warn' | 'bad' | 'muted';

function overallPosture(data: Overview): { tone: PostureTone; headline: string; detail: string } {
  const total = data.services.length;
  const healthy = healthyCount(data.services);
  const unhealthy = total - healthy;

  if (data.maintenance.enabled) {
    return {
      tone: 'warn',
      headline: 'Maintenance mode is active',
      detail: total > 0 ? `${healthy} of ${total} supervised services report healthy while maintenance is on.` : 'The control plane reports an active maintenance window.',
    };
  }
  if (unhealthy > 0) {
    return {
      tone: 'bad',
      headline: `${unhealthy} service${unhealthy === 1 ? '' : 's'} need attention`,
      detail: `${healthy} of ${total} supervised services report healthy. Review service health before taking further action.`,
    };
  }
  if (!data.recorder.healthy) {
    return {
      tone: 'bad',
      headline: 'Recorder is unhealthy',
      detail: 'The capture recorder reports unhealthy even though supervised services are responding.',
    };
  }
  if (total === 0) {
    return {
      tone: 'muted',
      headline: 'No services reported',
      detail: 'The backend returned an empty service list. Service health cannot be summarised.',
    };
  }
  return {
    tone: 'ok',
    headline: 'All supervised services operational',
    detail: `${total} supervised ${total === 1 ? 'service reports' : 'services report'} healthy, and the recorder is capturing.`,
  };
}

/* ------------------------------------------------------------------ */
/* Hero metric                                                         */
/* ------------------------------------------------------------------ */

function Metric({
  icon,
  label,
  value,
  sub,
  unavailable,
}: {
  icon: IconName;
  label: string;
  value: ReactNode;
  sub?: ReactNode;
  unavailable?: boolean;
}) {
  return (
    <div className={cx('ov-metric', unavailable && 'is-unavailable')}>
      <div className="ov-metric-head">
        <span className="ov-metric-label">{label}</span>
        <span className="ov-metric-icon" aria-hidden="true">
          <Icon name={icon} size={15} />
        </span>
      </div>
      {unavailable ? (
        <>
          <div className="stat-unavailable">Unavailable</div>
          <div className="ov-metric-sub">{sub}</div>
        </>
      ) : (
        <>
          <div className="ov-metric-value">{value}</div>
          {sub ? <div className="ov-metric-sub">{sub}</div> : null}
        </>
      )}
    </div>
  );
}

function StatusRow({ icon, label, value, sub }: { icon: IconName; label: string; value: ReactNode; sub?: ReactNode }) {
  return (
    <div className="sys-row">
      <span className="sys-icon" aria-hidden="true">
        <Icon name={icon} size={15} />
      </span>
      <div className="sys-main">
        <div className="sys-top">
          <span className="sys-label">{label}</span>
          <span className="sys-value">{value}</span>
        </div>
        {sub ? <div className="sys-sub">{sub}</div> : null}
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Telemetry (real /api/monitor/history samples only)                  */
/* ------------------------------------------------------------------ */

type MetricKey = 'cpu_percent' | 'memory_mb' | 'online_players' | 'gateway_latency_ms';

const CHART_SERIES: {
  key: MetricKey;
  label: string;
  icon: IconName;
  tone: 'gold' | 'blue' | 'green' | 'violet';
  format: (v: number) => string;
}[] = [
  { key: 'cpu_percent', label: 'CPU', icon: 'cpu', tone: 'gold', format: (v) => fmtPct(v) },
  { key: 'memory_mb', label: 'Memory', icon: 'database', tone: 'blue', format: (v) => fmtMem(v) },
  { key: 'online_players', label: 'Online players', icon: 'users', tone: 'green', format: (v) => fmtInt(v) },
  { key: 'gateway_latency_ms', label: 'Gateway latency', icon: 'activity', tone: 'violet', format: (v) => fmtMs(v) },
];

function samplingSummary(history: MonitorHistory | null): string {
  const interval = history?.interval_seconds ?? 15;
  const retention = history?.retention_minutes ?? 60;
  return `Blueprint samples CPU, memory, online players and gateway latency every ${interval} seconds while it runs and keeps ${retention} minutes (${fmtWindowMinutes(retention)}) of history. Missing measurements are shown as gaps — never estimated or filled in.`;
}

function TelemetrySection() {
  const history = useAsync<MonitorHistory>(
    (signal) => api<MonitorHistory>('/api/monitor/history?minutes=60', { signal }).then(normalizeMonitorHistory),
    [],
  );

  useInterval(() => history.reload(true), 30000);

  const samples = history.data?.samples ?? [];
  const domain = useMemo<[number, number] | null>(() => {
    if (samples.length === 0) return null;
    const first = samples[0].ts_ms;
    const last = samples[samples.length - 1].ts_ms;
    return [first, last > first ? last : first + 1];
  }, [samples]);

  if (history.loading && !history.data) {
    return (
      <section className="ov-telemetry-strip" aria-label="Live telemetry" role="status">
        <div className="ov-telemetry-strip-main">
          <span className="ov-telemetry-icon" aria-hidden="true">
            <Icon name="activity" size={16} />
          </span>
          <div>
            <div className="ov-telemetry-title">
              Live telemetry <span className="ov-telemetry-state">Loading</span>
            </div>
            <p className="ov-telemetry-text">Reading recent samples from Blueprint.</p>
          </div>
        </div>
      </section>
    );
  }

  if (history.error && !history.data) {
    return (
      <section className="ov-telemetry-strip is-error" aria-label="Live telemetry">
        <div className="ov-telemetry-strip-main">
          <span className="ov-telemetry-icon" aria-hidden="true">
            <Icon name="alertCircle" size={16} />
          </span>
          <div>
            <div className="ov-telemetry-title">
              Live telemetry <span className="ov-telemetry-state">Unavailable</span>
            </div>
            <p className="ov-telemetry-text">
              Blueprint could not read <code className="mono">/api/monitor/history</code> ({history.error.message}). No chart is drawn without real samples.
            </p>
          </div>
        </div>
      </section>
    );
  }

  if (samples.length < 2 || !domain) {
    return (
      <section className="ov-telemetry-strip" aria-label="Live telemetry">
        <div className="ov-telemetry-strip-main">
          <span className="ov-telemetry-icon" aria-hidden="true">
            <Icon name="activity" size={16} />
          </span>
          <div>
            <div className="ov-telemetry-title">
              Live telemetry <span className="ov-telemetry-state">Collecting history</span>
            </div>
            <p className="ov-telemetry-text">
              Charts appear once Blueprint has at least two real samples for CPU, memory, online players and gateway latency.
            </p>
          </div>
        </div>
        <details className="disclosure ov-telemetry-help">
          <summary>How sampling works</summary>
          <div className="ov-telemetry-help-body">{samplingSummary(history.data)}</div>
        </details>
      </section>
    );
  }

  const notes = history.data?.notes ?? [];
  const interval = history.data?.interval_seconds ?? 15;
  const retention = history.data?.retention_minutes ?? 60;

  return (
    <Card
      className="ov-telemetry"
      title="Live telemetry"
      actions={
        <span className="meta-stamp">
          {fmtInt(samples.length)} samples · every {interval}s · {fmtWindowMinutes(retention)} retention
        </span>
      }
    >
      <div className="ov-charts">
        {CHART_SERIES.map((s) => (
          <HistoryChart key={s.key} metric={s} samples={samples} domain={domain} maxGapMs={Math.max(interval * 3000, 45000)} />
        ))}
      </div>
      <details className="disclosure ov-telemetry-help">
        <summary>About these samples</summary>
        <div className="ov-telemetry-help-body">
          <p>{samplingSummary(history.data)}</p>
          {notes.length > 0 ? (
            <ul className="ov-chart-notes">
              {notes.map((n, i) => (
                <li key={i}>{n}</li>
              ))}
            </ul>
          ) : null}
        </div>
      </details>
    </Card>
  );
}

const CHART_W = 300;
const CHART_H = 90;
const CHART_PAD = 9;

function HistoryChart({
  metric,
  samples,
  domain,
  maxGapMs,
}: {
  metric: (typeof CHART_SERIES)[number];
  samples: MonitorHistorySample[];
  domain: [number, number];
  maxGapMs: number;
}) {
  const [t0, t1] = domain;
  const span = t1 - t0 || 1;
  const valueOf = (s: MonitorHistorySample): number | null => {
    const v = s[metric.key];
    return typeof v === 'number' && Number.isFinite(v) ? v : null;
  };

  const values = samples.map(valueOf).filter((v): v is number => v !== null);
  const latest = values.length > 0 ? values[values.length - 1] : null;
  const latestTs = (() => {
    for (let i = samples.length - 1; i >= 0; i -= 1) {
      if (valueOf(samples[i]) !== null) return samples[i].ts_ms;
    }
    return null;
  })();

  const rawMin = values.length > 0 ? Math.min(...values) : 0;
  const rawMax = values.length > 0 ? Math.max(...values) : 1;
  // Treat a series as flat when its displayed range is a single value (for
  // example CPU 0.00%–0.04% shown as 0%): draw a deliberate horizontal line at
  // that value instead of auto-scaling sub-visible noise into a false slope.
  const flat = values.length > 0 && (rawMax - rawMin === 0 || metric.format(rawMin) === metric.format(rawMax));
  let min = rawMin;
  let max = rawMax;
  if (flat) {
    const pad = rawMin === 0 ? 1 : Math.abs(rawMin) * 0.15;
    min = Math.max(0, rawMin - pad);
    max = rawMax + pad;
    if (min === max) max = min + 1;
  } else {
    const pad = (rawMax - rawMin) * 0.12;
    min = rawMin - pad;
    max = rawMax + pad;
    if (min < 0 && values.every((v) => v >= 0)) min = 0;
  }
  const range = max - min || 1;
  const flatY = rawMin === 0 ? CHART_H - CHART_PAD : CHART_H / 2;

  const yOf = (v: number): number => (flat ? flatY : CHART_PAD + (1 - (v - min) / range) * (CHART_H - CHART_PAD * 2));
  const xOf = (ts: number): number => Math.max(0, Math.min(CHART_W, ((ts - t0) / span) * CHART_W));

  // Break the line on nulls and on gaps longer than expected sampling.
  const segments: { x: number; y: number }[][] = [];
  let cur: { x: number; y: number }[] = [];
  let prevTs: number | null = null;
  for (const s of samples) {
    const v = valueOf(s);
    if (v === null) {
      if (cur.length > 0) segments.push(cur);
      cur = [];
      prevTs = null;
      continue;
    }
    if (prevTs !== null && s.ts_ms - prevTs > maxGapMs) {
      if (cur.length > 0) segments.push(cur);
      cur = [];
    }
    cur.push({ x: xOf(s.ts_ms), y: yOf(v) });
    prevTs = s.ts_ms;
  }
  if (cur.length > 0) segments.push(cur);

  const linePaths: string[] = [];
  const areaPaths: string[] = [];
  const dots: { x: number; y: number }[] = [];
  for (const seg of segments) {
    if (seg.length === 1) {
      dots.push(seg[0]);
      continue;
    }
    const line = seg.map((p, i) => `${i === 0 ? 'M' : 'L'} ${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join(' ');
    linePaths.push(line);
    if (!flat) {
      areaPaths.push(`M ${seg[0].x.toFixed(1)} ${CHART_H} ${line.replace(/^M/, 'L')} L ${seg[seg.length - 1].x.toFixed(1)} ${CHART_H} Z`);
    }
  }

  const enough = values.length >= 2 && segments.some((s) => s.length >= 2);

  return (
    <div className={cx('ov-chart', `ov-chart-${metric.tone}`)}>
      <div className="ov-chart-head">
        <span className="ov-chart-label">
          <Icon name={metric.icon} size={14} />
          {metric.label}
        </span>
        <span className="ov-chart-now" title={latestTs ? fmtDateTime24(latestTs) : undefined}>
          {latest !== null ? metric.format(latest) : '—'}
        </span>
      </div>
      {enough ? (
        <svg
          className="ov-chart-svg"
          viewBox={`0 0 ${CHART_W} ${CHART_H}`}
          preserveAspectRatio="none"
          role="img"
          aria-label={`${metric.label} over the collected window: ${fmtInt(values.length)} real samples, latest ${latest !== null ? metric.format(latest) : 'unavailable'}${flat ? ', flat at a constant value' : ''}`}
        >
          {flat ? <line className="ov-chart-base" x1={0} y1={flatY} x2={CHART_W} y2={flatY} vectorEffect="non-scaling-stroke" /> : null}
          {areaPaths.map((d, i) => (
            <path key={`a-${i}`} d={d} className="ov-chart-area" />
          ))}
          {linePaths.map((d, i) => (
            <path key={`l-${i}`} d={d} className="ov-chart-line" vectorEffect="non-scaling-stroke" />
          ))}
          {dots.map((p, i) => (
            <circle key={`d-${i}`} cx={p.x} cy={p.y} r={1.6} className="ov-chart-dot" />
          ))}
        </svg>
      ) : (
        <div className="ov-chart-collecting">
          <span>Collecting history</span>
          <span className="ov-chart-collecting-sub">Not enough real samples yet.</span>
        </div>
      )}
      <div className="ov-chart-foot">
        <span>{fmtTime(t0)}</span>
        <span className="ov-chart-range">
          {values.length > 0
            ? flat
              ? `Flat at ${metric.format(rawMin)}`
              : `Range ${metric.format(rawMin)} – ${metric.format(rawMax)}`
            : 'No data'}
        </span>
        <span>{fmtTime(t1)}</span>
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Technical details (provenance tucked away)                          */
/* ------------------------------------------------------------------ */

function TechnicalDetails({ data }: { data: Overview }) {
  const capture = data.recorder.latest_capture;
  const captureText = capture === null || capture === '' || capture === undefined ? '' : text(capture);
  return (
    <details className="disclosure ov-technical">
      <summary>
        <Icon name="terminal" size={15} />
        <span className="ov-technical-title">Technical details</span>
        <span className="ov-technical-hint">Build &amp; dataset</span>
      </summary>
      <div className="ov-technical-body">
        <dl className="kv kv-compact">
          <div className="kv-row">
            <dt>Commit</dt>
            <dd>{data.build.commit ? <MonoValue value={data.build.commit} display={shortSha(data.build.commit)} copyLabel="commit" /> : <span className="dv-empty">—</span>}</dd>
          </div>
          <div className="kv-row">
            <dt>Branch</dt>
            <dd className="mono">{data.build.branch || '—'}</dd>
          </div>
          <div className="kv-row">
            <dt>Client version</dt>
            <dd className="mono">{data.build.client_version || '—'}</dd>
          </div>
          <div className="kv-row">
            <dt>Dataset version</dt>
            <dd className="mono">{data.build.dataset_version || '—'}</dd>
          </div>
          <div className="kv-row">
            <dt>Binary SHA-256</dt>
            <dd>
              {data.build.binary_sha256 ? (
                <MonoValue value={data.build.binary_sha256} display={shortSha(data.build.binary_sha256)} copyLabel="binary SHA-256" />
              ) : (
                <span className="dv-empty">—</span>
              )}
            </dd>
          </div>
          <div className="kv-row">
            <dt>Verified tag</dt>
            <dd>
              {data.build.verified_tag ? (
                <span className="verified-tag" title={data.build.verified_tag}>
                  <Pill tone="gold" icon="shield">
                    {data.build.verified_tag}
                  </Pill>
                </span>
              ) : (
                <Pill tone="muted">Unverified</Pill>
              )}
            </dd>
          </div>
          <div className="kv-row">
            <dt>Dataset source</dt>
            <dd className="mono break-all">{data.dataset.source || '—'}</dd>
          </div>
          <div className="kv-row">
            <dt>Latest capture</dt>
            <dd>{captureText ? <span className="mono break-all">{captureText}</span> : <span className="dv-empty">No capture recorded</span>}</dd>
          </div>
          <div className="kv-row">
            <dt>Online source</dt>
            <dd className="mono">{data.online_source || 'unknown'}</dd>
          </div>
          <div className="kv-row">
            <dt>Server time</dt>
            <dd>{fmtDateTime24(data.server_time_ms)}</dd>
          </div>
        </dl>
      </div>
    </details>
  );
}

/* ------------------------------------------------------------------ */
/* Service rows, audit, skeleton                                       */
/* ------------------------------------------------------------------ */

function healthyCount(services: ServiceStatus[]): number {
  return services.filter((s) => s.healthy).length;
}

function ServiceRow({ svc }: { svc: ServiceStatus }) {
  const detail = text(svc.detail);
  return (
    <li className="svc-row">
      <span className={cx('status-dot', svc.healthy ? 'is-ok' : 'is-bad')} aria-hidden="true" />
      <div className="svc-main">
        <div className="svc-name">
          {svc.label} <span className="mono svc-id">{svc.id}</span>
        </div>
        <div className="svc-sub">
          {svc.port !== null ? (
            <>
              Port <span className="mono">{svc.port}</span>
            </>
          ) : (
            <>Port —</>
          )}
          <span className="sep">·</span>
          {svc.pid !== null ? (
            <>
              PID <span className="mono">{svc.pid}</span>
            </>
          ) : (
            <>PID —</>
          )}
        </div>
        {detail ? <div className="svc-detail">{detail}</div> : null}
      </div>
      <Pill tone={svc.healthy ? 'ok' : 'danger'} dot>
        {svc.healthy ? 'Healthy' : 'Unhealthy'}
      </Pill>
    </li>
  );
}

function AuditMiniTable({ entries }: { entries: AuditEntry[] }) {
  return (
    <div className="table-wrap">
      <table className="table table-compact">
        <thead>
          <tr>
            <th scope="col">Time</th>
            <th scope="col">Actor</th>
            <th scope="col">Action</th>
            <th scope="col">Target</th>
            <th scope="col">Result</th>
          </tr>
        </thead>
        <tbody>
          {entries.map((e, i) => (
            <tr key={`${text(e.id)}-${i}`}>
              <td className="nowrap" title={fmtDateTime24(e.ts_ms)}>
                {fmtRelative(e.ts_ms)}
              </td>
              <td className="mono">{e.actor}</td>
              <td className="mono">{e.action}</td>
              <td className="truncate-cell">{text(e.target) || '—'}</td>
              <td>
                <Pill tone={heuristicTone(e.result)}>{e.result || '—'}</Pill>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function OverviewSkeleton() {
  return (
    <div aria-hidden="true">
      <div className="ov-hero ov-hero-skeleton">
        <div className="ov-hero-head">
          <div className="ov-hero-id">
            <Skeleton className="sk-w-30 sk-h-16" />
            <Skeleton className="sk-w-50 sk-h-12 sk-mt-sm" />
          </div>
          <Skeleton className="sk-w-20 sk-h-16" />
        </div>
        <div className="ov-metrics">
          {[0, 1, 2, 3, 4].map((i) => (
            <div className="ov-metric" key={i}>
              <Skeleton className="sk-w-50 sk-h-10" />
              <Skeleton className="sk-w-40 sk-h-32 sk-mt" />
              <Skeleton className="sk-w-70 sk-mt-sm" />
            </div>
          ))}
        </div>
      </div>
      <div className="card">
        <Skeleton className="sk-w-25 sk-h-16" />
        <div className="ov-charts sk-mt-lg">
          {[0, 1, 2, 3].map((i) => (
            <div className="ov-chart" key={i}>
              <Skeleton className="sk-w-30" />
              <Skeleton className="sk-h-40 sk-mt" />
            </div>
          ))}
        </div>
      </div>
      <div className="grid grid-overview">
        <div className="stack">
          <div className="card">
            <Skeleton className="sk-w-25 sk-h-16" />
            <div className="stack-sm sk-mt-lg">
              <Skeleton className="sk-h-40" />
              <Skeleton className="sk-h-40" />
            </div>
          </div>
        </div>
        <div className="stack">
          <div className="card">
            <Skeleton className="sk-w-40 sk-h-16" />
            <div className="stack-sm sk-mt-lg">
              <Skeleton className="sk-h-12" />
              <Skeleton className="sk-h-12" />
              <Skeleton className="sk-h-12" />
              <Skeleton className="sk-h-12" />
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

import { useMemo } from 'react';
import type { ReactNode } from 'react';
import { api } from '../api';
import { useAsync, useInterval } from '../hooks';
import { normalizeMonitorHistory, normalizeOverview } from '../normalize';
import type { AuditEntry, MonitorHistory, MonitorHistorySample, Overview, ServiceStatus } from '../types';
import { cx, fmtDuration, fmtRelative, heuristicTone, shortSha, text, toNum } from '../format';
import { BrandEmblem } from '../components/Brand';
import { Icon } from '../components/Icons';
import type { IconName } from '../components/Icons';
import { isAdminRole, useDatabaseMode, useSession } from '../session';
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
  { href: '#/catalog', label: 'Catalog', icon: 'book' },
  { href: '#/sparrow', label: 'Sparrow Post', icon: 'send' },
  { href: '#/rewards', label: 'Rewards', icon: 'sliders' },
  { href: '#/clockwork', label: 'Clockwork', icon: 'activity' },
  { href: '#/archive', label: 'Archive', icon: 'archive' },
  { href: '#/services', label: 'Services', icon: 'server' },
];

export function OverviewPage() {
  const { user } = useSession();
  const dbMode = useDatabaseMode();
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
  const lifecycleStates = data.services.map(serviceLifecycle);
  const attentionCount = lifecycleStates.filter((s) => s === 'failed' || s === 'degraded').length;
  const stoppedCount = lifecycleStates.filter((s) => s === 'stopped').length;
  const unknownCount = lifecycleStates.filter((s) => s === 'unknown').length;
  const total = data.services.length;
  const overall = overallPosture(data);
  const backupUnavailable = data.last_backup === null;
  const ratio = total > 0 ? healthy / total : 0;

  return (
    <>
      {header}

      <CapabilityNotice id="overview" />

      {dbMode || data.database_mode ? (
        <div className="stack-sm">
          <InlineAlert tone="info" compact icon="database" title="Database mode active">
            Registered accounts and online sessions are read from PostgreSQL (<span className="mono">game.v_account_summary</span> /{' '}
            <span className="mono">ops.v_online_sessions</span>); local save files are not read. See{' '}
            <a href="#/settings">Settings</a> for database health and documented read-model gaps.
          </InlineAlert>
        </div>
      ) : null}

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

      <section className={cx('ws-command', `is-${overall.tone}`)} aria-label="Workshop posture">
        <div className="ws-command-main">
          <span className="ws-command-status">
            <span className="ws-signal" aria-hidden="true" />
            Workshop posture
          </span>
          <h2 className="ws-command-title">{overall.headline}</h2>
          <p className="ws-command-detail">{overall.detail}</p>

          <div className="ws-command-actions">
            <a className="btn btn-primary btn-sm" href="#/services">
              <Icon name="server" size={14} />
              Open services
            </a>
            <a className="btn btn-sm" href="#/clockwork">
              <Icon name="activity" size={14} />
              Live diagnostics
            </a>
            {maintenance.enabled ? (
              <Pill tone="warn" dot>
                Maintenance on
              </Pill>
            ) : null}
            {loadedAt ? <span className="meta-stamp">Snapshot {fmtDateTime24(loadedAt)}</span> : null}
          </div>

          <div className="ws-quick" role="navigation" aria-label="Quick links">
            <span className="ws-quick-label">Jump to</span>
            {QUICK_LINKS.map((l) => (
              <a href={l.href} key={l.href}>
                <Icon name={l.icon} size={13} />
                <span>{l.label}</span>
              </a>
            ))}
          </div>
        </div>

        <div className="ws-dial-wrap">
          <div className="ws-dial">
            <svg viewBox="0 0 120 120" aria-hidden="true">
              <g className="ws-dial-ticks">
                {Array.from({ length: 24 }, (_, i) => {
                  const angle = (i * 15 * Math.PI) / 180;
                  const outer = i % 2 === 0 ? 57 : 54;
                  return (
                    <line
                      key={i}
                      x1={60 + Math.cos(angle) * 50}
                      y1={60 + Math.sin(angle) * 50}
                      x2={60 + Math.cos(angle) * outer}
                      y2={60 + Math.sin(angle) * outer}
                    />
                  );
                })}
              </g>
              <circle className="ws-dial-ring" cx="60" cy="60" r="42" />
              <circle className="ws-dial-track" cx="60" cy="60" r="42" transform="rotate(-90 60 60)" />
              {total > 0 ? (
                <circle
                  className="ws-dial-value"
                  cx="60"
                  cy="60"
                  r="42"
                  strokeDasharray={2 * Math.PI * 42}
                  strokeDashoffset={2 * Math.PI * 42 * (1 - ratio)}
                  transform="rotate(-90 60 60)"
                />
              ) : null}
            </svg>
            <div className="ws-dial-center">
              <span className="ws-dial-number">{total === 0 ? '—' : `${healthy}/${total}`}</span>
              <span className="ws-dial-label">services healthy</span>
              <span className="ws-dial-caption">{total > 0 ? `${Math.round(ratio * 100)}%` : 'no endpoints'}</span>
            </div>
          </div>
        </div>

        <div className="ws-instruments">
          <Instrument
            icon="users"
            label="Online players"
            unavailable={data.online_players === null}
            value={fmtInt(data.online_players)}
            sub={<>Source: <span className="mono">{data.online_source || 'unknown'}</span></>}
          />
          <Instrument
            icon="user"
            label="Registered accounts"
            value={fmtInt(data.registered_accounts)}
            sub={
              data.account_class_counts ? (
                <span title="Account classes are heuristic classifications from account naming conventions, not authoritative identity metadata.">
                  {fmtInt(data.account_class_counts.tester)} testers · {fmtInt(data.account_class_counts.synthetic)} synthetic ·{' '}
                  {fmtInt(data.account_class_counts.unknown)} unclassified · {fmtInt(data.account_class_counts.player)} players (heuristic)
                </span>
              ) : (
                data.database_mode ? 'Accounts registered in game.v_account_summary (database mode)' : 'Accounts in the local save registry'
              )
            }
          />
          <Instrument
            icon="server"
            label="Services healthy"
            value={
              total === 0 ? (
                '—'
              ) : (
                <>
                  {healthy}
                  <small> / {total}</small>
                </>
              )
            }
            sub={
              total === 0
                ? 'No services reported'
                : attentionCount > 0
                  ? `${attentionCount} need${attentionCount === 1 ? 's' : ''} attention`
                  : healthy === total
                    ? 'All supervised processes healthy'
                    : `${stoppedCount} stopped · ${unknownCount} unknown`
            }
          />
          <Instrument
            icon="clock"
            label="Blueprint uptime"
            value={fmtDuration(data.uptime.blueprint_seconds)}
            sub={
              data.uptime.gateway_seconds === null || data.uptime.gateway_seconds === undefined ? (
                <>Game server process: <span className="unavailable-inline">Offline / unavailable</span></>
              ) : (
                <>Game server process: {fmtDuration(data.uptime.gateway_seconds)}</>
              )
            }
          />
          <Instrument
            icon="cpu"
            label="Blueprint process"
            value={
              <span className="ws-dual">
                <span>
                  {data.telemetry?.blueprint_process?.cpu_percent === null || data.telemetry?.blueprint_process?.cpu_percent === undefined ? (
                    <span className="stat-unavailable sm">Unavailable</span>
                  ) : (
                    fmtPct(data.telemetry.blueprint_process.cpu_percent)
                  )}
                  <small> CPU</small>
                </span>
                <span>
                  {data.telemetry?.blueprint_process?.memory_mb === null || data.telemetry?.blueprint_process?.memory_mb === undefined ? (
                    <span className="stat-unavailable sm">Unavailable</span>
                  ) : (
                    fmtMem(data.telemetry.blueprint_process.memory_mb)
                  )}
                  <small> RAM</small>
                </span>
              </span>
            }
            sub={
              data.telemetry?.blueprint_process
                ? `Blueprint backend · PID ${data.telemetry.blueprint_process.pid} · average CPU since start`
                : 'Blueprint process metrics unavailable'
            }
          />
          <Instrument
            icon="server"
            label="Game server process"
            unavailable={data.telemetry?.game_server_process === null || data.telemetry?.game_server_process === undefined}
            value={
              data.telemetry?.game_server_process ? (
                <span className="ws-dual">
                  <span>
                    {data.telemetry.game_server_process.cpu_percent === null ? (
                      <span className="stat-unavailable sm">Unavailable</span>
                    ) : (
                      fmtPct(data.telemetry.game_server_process.cpu_percent)
                    )}
                    <small> CPU</small>
                  </span>
                  <span>
                    {data.telemetry.game_server_process.memory_mb === null ? (
                      <span className="stat-unavailable sm">Unavailable</span>
                    ) : (
                      fmtMem(data.telemetry.game_server_process.memory_mb)
                    )}
                    <small> RAM</small>
                  </span>
                </span>
              ) : (
                'Offline'
              )
            }
            sub={
              data.telemetry?.game_server_process
                ? `tinsley-server.exe · PID ${data.telemetry.game_server_process.pid} · average CPU since start`
                : 'No game server process is running — never estimated'
            }
          />
          <Instrument
            icon="clock"
            label="Last sample"
            unavailable={data.telemetry?.sampled_at_ms === null || data.telemetry?.sampled_at_ms === undefined}
            value={
              data.telemetry?.sampled_at_ms !== null && data.telemetry?.sampled_at_ms !== undefined ? (
                fmtRelative(data.telemetry.sampled_at_ms)
              ) : (
                'Unavailable'
              )
            }
            sub={
              data.telemetry?.sampled_at_ms !== null && data.telemetry?.sampled_at_ms !== undefined
                ? `Native Win32 probe · ${fmtDateTime24(data.telemetry.sampled_at_ms)} · every 15 s`
                : 'No telemetry sample recorded yet'
            }
          />
          <Instrument
            icon="activity"
            label="Host"
            value={
              <span className="ws-dual">
                <span>
                  {data.telemetry?.host?.cpu_percent === null || data.telemetry?.host?.cpu_percent === undefined ? (
                    <span className="stat-unavailable sm">Unavailable</span>
                  ) : (
                    fmtPct(data.telemetry.host.cpu_percent)
                  )}
                  <small> CPU</small>
                </span>
                <span>
                  {data.telemetry?.host?.memory_used_mb === null || data.telemetry?.host?.memory_used_mb === undefined ? (
                    <span className="stat-unavailable sm">Unavailable</span>
                  ) : (
                    fmtMem(data.telemetry.host.memory_used_mb)
                  )}
                  <small> used</small>
                </span>
              </span>
            }
            sub={
              data.telemetry?.host?.memory_total_mb !== null && data.telemetry?.host?.memory_total_mb !== undefined
                ? `Host-wide · ${fmtMem(data.telemetry.host.memory_total_mb)} total physical memory`
                : 'Host-wide metrics unavailable'
            }
          />
        </div>
      </section>

      <TelemetrySection />

      <div className="ws-ov-grid">
        <div className="ws-stack">
          <Card
            title="Service topology"
            actions={
              <>
                <span className="meta-stamp">
                  {healthy} of {total} healthy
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
              <Topology services={data.services} />
            )}
          </Card>

          <Card
            title="Service ledger"
            actions={<span className="meta-stamp">Local loopback endpoints</span>}
            flush
          >
            {data.services.length === 0 ? (
              <div className="pad-x">
                <EmptyState compact icon="server" title="No services reported" hint="The backend returned an empty service list." />
              </div>
            ) : (
              <ul className="ws-service-ledger ws-service-ledger-pad">
                {data.services.map((svc) => (
                  <ServiceLedgerRow key={svc.id} svc={svc} />
                ))}
              </ul>
            )}
          </Card>
        </div>

        <div className="ws-stack">
          <Card title="System status">
            <div className="ws-status-ledger">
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

function serviceLifecycle(svc: ServiceStatus): string {
  const s = (svc.lifecycle_state ?? '').trim().toLowerCase();
  if (s) return s;
  return svc.healthy ? 'running' : 'unknown';
}

const LIFECYCLE_LABELS: Record<string, string> = {
  running: 'Running',
  stopped: 'Stopped',
  starting: 'Starting',
  stopping: 'Stopping',
  degraded: 'Degraded',
  failed: 'Failed',
  unknown: 'Unknown',
};

const LIFECYCLE_TONES: Record<string, 'ok' | 'warn' | 'danger' | 'muted'> = {
  running: 'ok',
  stopped: 'muted',
  starting: 'warn',
  stopping: 'warn',
  degraded: 'warn',
  failed: 'danger',
  unknown: 'muted',
};

function lifecycleLabel(svc: ServiceStatus): string {
  const s = serviceLifecycle(svc);
  return LIFECYCLE_LABELS[s] ?? s;
}

function lifecycleTone(svc: ServiceStatus): 'ok' | 'warn' | 'danger' | 'muted' {
  return LIFECYCLE_TONES[serviceLifecycle(svc)] ?? 'muted';
}

function overallPosture(data: Overview): { tone: PostureTone; headline: string; detail: string } {
  const total = data.services.length;
  const states = data.services.map(serviceLifecycle);
  const running = states.filter((s) => s === 'running').length;
  const stopped = states.filter((s) => s === 'stopped').length;
  const neutral = states.filter((s) => s === 'stopped' || s === 'unknown').length;
  const attention = states.filter((s) => s === 'failed' || s === 'degraded').length;
  const starting = states.filter((s) => s === 'starting' || s === 'stopping').length;

  if (data.maintenance.enabled) {
    return {
      tone: 'warn',
      headline: 'Maintenance mode is active',
      detail: total > 0 ? `${running} of ${total} supervised services report running while maintenance is on.` : 'The control plane reports an active maintenance window.',
    };
  }
  if (attention > 0) {
    return {
      tone: 'bad',
      headline: `${attention} service${attention === 1 ? '' : 's'} need attention`,
      detail: `${running} of ${total} supervised services are running; ${attention} report a failed or degraded lifecycle state.`,
    };
  }
  if (total === 0) {
    return {
      tone: 'muted',
      headline: 'No services reported',
      detail: 'The backend returned an empty service list. Service health cannot be summarised.',
    };
  }
  if (neutral === total) {
    return {
      tone: 'muted',
      headline: stopped > 0 ? `${stopped} service${stopped === 1 ? '' : 's'} stopped` : 'Service state is unknown',
      detail: stopped > 0
        ? 'Stopped states were recorded by operator control or isolated shutdown. No unexpected termination is indicated.'
        : 'No listener responded and no desired state was recorded, so a failure cannot be inferred from the missing listener alone.',
    };
  }
  if (starting > 0) {
    return {
      tone: 'warn',
      headline: `${running} running, ${starting} transitioning`,
      detail: 'A control action is in progress; lifecycle state refreshes with the next bounded probe.',
    };
  }
  if (running === total && !data.recorder.healthy && serviceLifecycle(data.services.find((s) => s.id === 'recorder_gateway') ?? data.services[0]) === 'running') {
    return {
      tone: 'bad',
      headline: 'Recorder is unhealthy',
      detail: 'The capture recorder reports unhealthy even though supervised services are responding.',
    };
  }
  const cold = total - running;
  return {
    tone: 'ok',
    headline: cold === 0 ? 'All supervised services operational' : 'Blueprint operational; local game services idle',
    detail: cold === 0
      ? `${running} supervised ${running === 1 ? 'service reports' : 'services report'} running.`
      : `${running} of ${total} services are running; ${stopped} intentionally stopped, ${neutral - stopped} unknown. Blueprint remains available independently.`,
  };
}

/* ------------------------------------------------------------------ */
/* Hero instrument                                                     */
/* ------------------------------------------------------------------ */

function Instrument({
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
    <div className={cx('ws-instrument', unavailable && 'is-unavailable')}>
      <div className="ws-instrument-label">
        <Icon name={icon} size={13} />
        <span>{label}</span>
      </div>
      <div className="ws-instrument-value">{unavailable ? 'Unavailable' : value}</div>
      {sub ? <div className="ws-instrument-sub">{sub}</div> : null}
    </div>
  );
}

function StatusRow({ icon, label, value, sub }: { icon: IconName; label: string; value: ReactNode; sub?: ReactNode }) {
  return (
    <div className="ws-status-row">
      <Icon name={icon} size={15} />
      <div>
        <div className="ws-status-row-label">{label}</div>
        <div className="ws-status-row-value">{value}</div>
        {sub ? <div className="ws-status-row-sub">{sub}</div> : null}
      </div>
      <div className="ws-status-row-end" />
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Service topology and ledger                                         */
/* ------------------------------------------------------------------ */

function Topology({ services }: { services: ServiceStatus[] }) {
  return (
    <div className="ws-topology">
      <div className="ws-topology-core">
        <BrandEmblem size={34} />
        <div>
          <strong>Blueprint control plane</strong>
          <span>Observes each local endpoint and reports the live posture above.</span>
        </div>
      </div>
      <div className="ws-topology-links">
        {services.map((svc) => (
          <div className="ws-endpoint" key={svc.id}>
            <div className="ws-endpoint-head">
              <span className="ws-endpoint-name">
                <span className={cx('status-dot', serviceLifecycle(svc) === 'running' ? 'is-ok' : serviceLifecycle(svc) === 'failed' || serviceLifecycle(svc) === 'degraded' ? 'is-bad' : '')} aria-hidden="true" />
                {svc.label}
              </span>
              <Pill tone={lifecycleTone(svc)} dot title={svc.lifecycle_reason ?? undefined}>
                {lifecycleLabel(svc)}
              </Pill>
            </div>
            <div className="ws-endpoint-meta">
              <span>Port <span className="mono">{svc.port ?? '—'}</span></span>
              <span>PID <span className="mono">{svc.pid ?? '—'}</span></span>
              <span>Ownership <span className="mono">{svc.ownership || 'not_running'}</span></span>
            </div>
            {svc.desired_state ? <div className="ws-endpoint-detail">Desired state: <span className="mono">{svc.desired_state}</span>{svc.lifecycle_reason ? ` · ${svc.lifecycle_reason}` : ''}</div> : null}
            {text(svc.detail) ? <div className="ws-endpoint-detail">{text(svc.detail)}</div> : null}
          </div>
        ))}
      </div>
    </div>
  );
}

function ServiceLedgerRow({ svc }: { svc: ServiceStatus }) {
  const detail = text(svc.detail);
  return (
    <li className="ws-service-row">
      <span className={cx('status-dot', serviceLifecycle(svc) === 'running' ? 'is-ok' : serviceLifecycle(svc) === 'failed' || serviceLifecycle(svc) === 'degraded' ? 'is-bad' : '')} aria-hidden="true" />
      <div className="ws-service-row-main">
        <div className="ws-service-row-name">
          <span className="ws-service-row-title">{svc.label}</span>
          <span className="mono svc-id">{svc.id}</span>
        </div>
        <div className="ws-service-row-sub">
          <span className="ws-service-meta">
            Port <span className="mono">{svc.port ?? '—'}</span>
          </span>{' '}
          <span className="sep">·</span>{' '}
          <span className="ws-service-meta">
            PID <span className="mono">{svc.pid ?? '—'}</span>
          </span>{' '}
          <span className="sep">·</span>{' '}
          <span className="ws-service-meta">
            Ownership <span className="mono">{svc.ownership || 'not_running'}</span>
          </span>
          {svc.desired_state ? (
            <>
              {' '}
              <span className="sep">·</span>{' '}
              <span className="ws-service-meta">
                Desired <span className="mono">{svc.desired_state}</span>
              </span>
            </>
          ) : null}
          {detail ? (
            <>
              {' '}
              <span className="sep">·</span>{' '}
              <span className="ws-service-row-detail">{detail}</span>
            </>
          ) : null}
        </div>
      </div>
      <Pill tone={lifecycleTone(svc)} dot title={svc.lifecycle_reason ?? undefined}>
        {lifecycleLabel(svc)}
      </Pill>
    </li>
  );
}

/* ------------------------------------------------------------------ */
/* Telemetry (real /api/monitor/history samples only)                  */
/* ------------------------------------------------------------------ */

type MetricKey =
  | 'cpu_percent'
  | 'memory_mb'
  | 'online_players'
  | 'gateway_latency_ms'
  | 'blueprint_memory_mb'
  | 'host_cpu_percent'
  | 'host_memory_used_mb';

const CHART_SERIES: {
  key: MetricKey;
  label: string;
  icon: IconName;
  tone: 'gold' | 'slate' | 'sage' | 'warm';
  format: (v: number) => string;
  feature?: boolean;
  meaning: string;
}[] = [
  {
    key: 'gateway_latency_ms',
    label: 'Gateway TCP probe',
    icon: 'activity',
    tone: 'gold',
    format: (v) => fmtMs(v),
    feature: true,
    meaning: 'Loopback TCP connect time to the local game gateway port; this is a control-plane reachability probe, not player network latency.',
  },
  { key: 'cpu_percent', label: 'Game server CPU', icon: 'cpu', tone: 'slate', format: (v) => fmtPct(v), meaning: 'Game server process (tinsley-server.exe) average CPU since process start.' },
  { key: 'memory_mb', label: 'Game server memory', icon: 'database', tone: 'sage', format: (v) => fmtMem(v), meaning: 'Game server process working set.' },
  { key: 'blueprint_memory_mb', label: 'Blueprint process memory', icon: 'layers', tone: 'sage', format: (v) => fmtMem(v), meaning: 'Blueprint backend process working set.' },
  { key: 'host_cpu_percent', label: 'Host CPU', icon: 'activity', tone: 'warm', format: (v) => fmtPct(v), meaning: 'Host-wide CPU utilization between samples.' },
  { key: 'host_memory_used_mb', label: 'Host memory used', icon: 'database', tone: 'warm', format: (v) => fmtMem(v), meaning: 'Host-wide physical memory in use.' },
  { key: 'online_players', label: 'Online players', icon: 'users', tone: 'warm', format: (v) => fmtInt(v), meaning: 'Fresh sessions reported by the gateway session registry.' },
];

function samplingSummary(history: MonitorHistory | null): string {
  const interval = history?.interval_seconds ?? 15;
  const retention = history?.retention_minutes ?? 60;
  return `Blueprint samples game server process, Blueprint process, host metrics, online players and the gateway TCP probe every ${interval} seconds while it runs and keeps ${retention} minutes (${fmtWindowMinutes(retention)}) of history. Missing or offline measurements are shown as gaps and marked Unavailable now — never estimated, back-filled or presented as current.`;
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
      <Card className="ws-telemetry" title="Live telemetry" actions={<span className="meta-stamp">Reading recent samples</span>}>
        <div className="ws-telemetry-state" role="status">
          <Icon name="activity" size={17} />
          <div>
            <strong>Reading the workshop instruments</strong>
            Waiting for the first real samples from Blueprint.
          </div>
        </div>
      </Card>
    );
  }

  if (history.error && !history.data) {
    return (
      <Card className="ws-telemetry" title="Live telemetry" actions={<span className="meta-stamp">Unavailable</span>}>
        <div className="ws-telemetry-state" role="status">
          <Icon name="alertCircle" size={17} />
          <div>
            <strong>Telemetry could not be read</strong>
            Blueprint could not read <code className="mono">/api/monitor/history</code> ({history.error.message}). No chart is drawn without real samples.
          </div>
        </div>
      </Card>
    );
  }

  if (samples.length < 2 || !domain) {
    return (
      <Card className="ws-telemetry" title="Live telemetry" actions={<span className="meta-stamp">Collecting history</span>}>
        <div className="ws-telemetry-state" role="status">
          <Icon name="activity" size={17} />
          <div>
            <strong>Collecting history</strong>
            Charts appear once Blueprint has at least two real samples for CPU, memory, online players and gateway latency.
          </div>
        </div>
        <details className="disclosure ws-telemetry-help">
          <summary>How sampling works</summary>
          <div className="ws-telemetry-help-body">{samplingSummary(history.data)}</div>
        </details>
      </Card>
    );
  }

  const notes = history.data?.notes ?? [];
  const interval = history.data?.interval_seconds ?? 15;
  const retention = history.data?.retention_minutes ?? 60;

  return (
    <Card
      className="ws-telemetry"
      title="Live telemetry"
      actions={
        <span className="meta-stamp">
          {fmtInt(samples.length)} samples · every {interval}s · {fmtWindowMinutes(retention)} window
        </span>
      }
    >
      <div className="ws-telemetry-grid">
        {CHART_SERIES.map((s) => (
          <HistoryChart
            key={s.key}
            metric={s}
            samples={samples}
            domain={domain}
            maxGapMs={Math.max(interval * 3000, 45000)}
            feature={Boolean(s.feature)}
          />
        ))}
      </div>
      <div className="ws-telemetry-note">
        <Icon name="info" size={14} />
        <div>
          <strong>Real samples only. Current values come only from the latest sample; historical charts never present an old value as current.</strong>{' '}
          {samplingSummary(history.data)}
          {notes.length > 0 ? (
            <details className="disclosure ws-telemetry-help">
              <summary>Sample notes</summary>
              <ul className="ov-chart-notes">
                {notes.map((n, i) => (
                  <li key={i}>{n}</li>
                ))}
              </ul>
            </details>
          ) : null}
        </div>
      </div>
    </Card>
  );
}

const CHART_W = 360;
const CHART_H = 110;
const CHART_PAD_X = 6;
const CHART_PAD_Y = 10;

function HistoryChart({
  metric,
  samples,
  domain,
  maxGapMs,
  feature,
}: {
  metric: (typeof CHART_SERIES)[number];
  samples: MonitorHistorySample[];
  domain: [number, number];
  maxGapMs: number;
  feature?: boolean;
}) {
  const [t0, t1] = domain;
  const span = t1 - t0 || 1;
  const valueOf = (s: MonitorHistorySample): number | null => {
    const v = s[metric.key];
    return typeof v === 'number' && Number.isFinite(v) ? v : null;
  };

  const values = samples.map(valueOf).filter((v): v is number => v !== null);
  const lastSampleValue = samples.length > 0 ? valueOf(samples[samples.length - 1]) : null;
  const latest = values.length > 0 ? values[values.length - 1] : null;
  const latestTs = (() => {
    for (let i = samples.length - 1; i >= 0; i -= 1) {
      if (valueOf(samples[i]) !== null) return samples[i].ts_ms;
    }
    return null;
  })();
  const currentUnavailable = samples.length > 0 && lastSampleValue === null;
  const hasHistory = latest !== null;

  const rawMin = values.length > 0 ? Math.min(...values) : 0;
  const rawMax = values.length > 0 ? Math.max(...values) : 1;
  const flat = values.length > 0 && (rawMax - rawMin === 0 || metric.format(rawMin) === metric.format(rawMax));
  let min = rawMin;
  let max = rawMax;
  if (flat) {
    const pad = rawMin === 0 ? 1 : Math.abs(rawMin) * 0.15;
    min = Math.max(0, rawMin - pad);
    max = rawMax + pad;
    if (min === max) max = min + 1;
  } else {
    const pad = (rawMax - rawMin) * 0.14;
    min = rawMin - pad;
    max = rawMax + pad;
    if (min < 0 && values.every((v) => v >= 0)) min = 0;
  }
  const range = max - min || 1;
  const flatY = rawMin === 0 ? CHART_H - CHART_PAD_Y : CHART_H / 2;

  const yOf = (v: number): number => (flat ? flatY : CHART_PAD_Y + (1 - (v - min) / range) * (CHART_H - CHART_PAD_Y * 2));
  const xOf = (ts: number): number => Math.max(CHART_PAD_X, Math.min(CHART_W - CHART_PAD_X, CHART_PAD_X + ((ts - t0) / span) * (CHART_W - CHART_PAD_X * 2)));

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
  const fillId = `ws-fill-${metric.key}`;
  const gradient = metric.tone === 'gold' ? '#C6AE7D' : metric.tone === 'slate' ? '#A7C0D9' : metric.tone === 'sage' ? '#9DC8B4' : '#D4B98A';

  return (
    <div className={cx('ws-chart', `is-${metric.tone}`, feature && 'ws-chart-feature')}>
      <div className="ws-chart-head">
        <span className="ws-chart-title" title={metric.meaning}>
          <Icon name={metric.icon} size={13} />
          {metric.label}
        </span>
        <span
          className={cx('ws-chart-now', currentUnavailable && 'is-unavailable')}
          title={currentUnavailable ? 'The latest sample has no measurement (offline or unavailable).' : latestTs ? fmtDateTime24(latestTs) : undefined}
        >
          {currentUnavailable ? (
            'Unavailable now'
          ) : lastSampleValue !== null ? (
            metric.format(lastSampleValue)
          ) : (
            '—'
          )}
        </span>
      </div>
      {currentUnavailable && hasHistory && latestTs !== null ? (
        <div className="ws-chart-lastvalid">
          Last valid measurement: {metric.format(latest as number)} at {fmtTime(latestTs)} ({fmtRelative(latestTs)})
        </div>
      ) : currentUnavailable ? (
        <div className="ws-chart-lastvalid">No valid measurement in this window.</div>
      ) : (
        <div className="ws-chart-lastvalid is-live" title={metric.meaning}>
          {metric.meaning}
        </div>
      )}
      <div className="ws-chart-plot">
        {enough ? (
          <svg
            className="ws-chart-svg"
            viewBox={`0 0 ${CHART_W} ${CHART_H}`}
            preserveAspectRatio="none"
            role="img"
            aria-label={`${metric.label} history over the collected window: ${fmtInt(values.length)} real samples, ${currentUnavailable ? 'unavailable in the latest sample' : `current ${lastSampleValue !== null ? metric.format(lastSampleValue) : 'unavailable'}`}, last valid ${latest !== null ? metric.format(latest) : 'none'}${flat ? ', flat at a constant value' : ''}`}
          >
            <defs>
              <linearGradient id={fillId} x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stopColor={gradient} stopOpacity="0.28" />
                <stop offset="100%" stopColor={gradient} stopOpacity="0" />
              </linearGradient>
            </defs>
            {[0.25, 0.5, 0.75].map((f) => (
              <line key={`h-${f}`} className="ws-chart-grid" x1={0} y1={CHART_H * f} x2={CHART_W} y2={CHART_H * f} vectorEffect="non-scaling-stroke" />
            ))}
            {[0.25, 0.5, 0.75].map((f) => (
              <line key={`v-${f}`} className="ws-chart-grid" x1={CHART_W * f} y1={0} x2={CHART_W * f} y2={CHART_H} vectorEffect="non-scaling-stroke" />
            ))}
            {flat ? <line className="ws-chart-zero" x1={0} y1={flatY} x2={CHART_W} y2={flatY} vectorEffect="non-scaling-stroke" /> : null}
            {areaPaths.map((d, i) => (
              <path key={`a-${i}`} d={d} fill={`url(#${fillId})`} />
            ))}
            {linePaths.map((d, i) => (
              <path key={`l-${i}`} d={d} className="ws-chart-line" vectorEffect="non-scaling-stroke" />
            ))}
            {dots.map((p, i) => (
              <circle key={`d-${i}`} cx={p.x} cy={p.y} r={2} className="ws-chart-dot" />
            ))}
            {latestTs !== null ? (
              <circle cx={xOf(latestTs)} cy={yOf(latest as number)} r={3} className="ws-chart-dot" />
            ) : null}
          </svg>
        ) : (
          <div className="ws-chart-empty">
            <strong>Collecting history</strong>
            <span>Not enough real samples yet.</span>
          </div>
        )}
      </div>
      <div className="ws-chart-foot">
        <span>{fmtTime(t0)}</span>
        <span className="ws-chart-range">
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
            <dt>Build commit (embedded at build)</dt>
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
/* Audit and skeleton                                                  */
/* ------------------------------------------------------------------ */

function healthyCount(services: ServiceStatus[]): number {
  return services.filter((s) => serviceLifecycle(s) === 'running' && s.healthy).length;
}

function AuditMiniTable({ entries }: { entries: AuditEntry[] }) {
  return (
    <div className="table-wrap ws-audit-table">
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
      <div className="ws-command">
        <div className="ws-command-main">
          <Skeleton className="sk-w-20 sk-h-12" />
          <Skeleton className="sk-w-50 sk-h-48 sk-mt" />
          <Skeleton className="sk-w-70 sk-h-12 sk-mt-sm" />
        </div>
        <div className="ws-dial-wrap">
          <div className="ws-dial">
            <Skeleton className="sk-w-100 sk-h-100" />
          </div>
        </div>
      </div>
      <div className="card ws-telemetry">
        <Skeleton className="sk-w-25 sk-h-16" />
        <div className="ws-telemetry-grid sk-mt-lg">
          {[0, 1, 2, 3].map((i) => (
            <div className="ws-chart" key={i}>
              <Skeleton className="sk-w-40" />
              <Skeleton className="sk-h-48 sk-mt" />
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

import { useMemo } from 'react';
import { api } from '../api';
import { useAsync, useInterval } from '../hooks';
import { normalizeOverview } from '../normalize';
import type { AuditEntry, Overview, ServiceStatus } from '../types';
import {
  cx,
  fmtDateTime,
  fmtDuration,
  fmtMemoryMb,
  fmtNumber,
  fmtPercent,
  fmtRelative,
  heuristicTone,
  shortSha,
  text,
  titleCase,
} from '../format';
import { Icon } from '../components/Icons';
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
  StatCard,
} from '../components/ui';

export function OverviewPage() {
  const { user } = useSession();
  const isAdmin = isAdminRole(user.role);
  const { data, error, loading, reload, loadedAt } = useAsync<Overview>(
    (signal) => api<Overview>('/api/overview', { signal }).then(normalizeOverview),
    [],
  );

  useInterval(() => reload(true), 20000);

  const header = (
    <PageHeader
      eyebrow="Command Center"
      title="Overview"
      description="Live posture of the Blueprint control plane, the game services it supervises and the state of the world data."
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

  const onlineUnavailable = data.online_players === null;
  const cpuUnavailable = data.cpu_percent === null;
  const memUnavailable = data.memory_mb === null;
  const backupUnavailable = data.last_backup === null;
  const maintenance = data.maintenance;

  return (
    <>
      {header}

      <CapabilityNotice id="overview" />

      {error ? (
        <div className="stack-sm">
          <InlineAlert tone="warn" title="Refresh failed — showing the last successful snapshot" actions={<button type="button" className="btn btn-sm" onClick={() => reload(true)}>Retry</button>}>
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

      <div className="stat-grid">
        <StatCard
          label="Online players"
          icon="users"
          unavailable={onlineUnavailable}
          unavailableNote={`Source: ${data.online_source || 'unknown'}.`}
          value={fmtNumber(data.online_players, true)}
          sub={
            <>
              Source: <span className="mono">{data.online_source || 'unknown'}</span>
            </>
          }
        />
        <StatCard
          label="Registered accounts"
          icon="user"
          value={fmtNumber(data.registered_accounts, true)}
          sub="Accounts discovered in the local save registry."
        />
        <StatCard
          label="Control plane uptime"
          icon="clock"
          value={fmtDuration(data.uptime.blueprint_seconds)}
          sub={
            data.uptime.gateway_seconds === null || data.uptime.gateway_seconds === undefined ? (
              <>
                Game gateway process: <span className="unavailable-inline">Unavailable</span>
              </>
            ) : (
              <>Blueprint service · game gateway process: {fmtDuration(data.uptime.gateway_seconds)}</>
            )
          }
        />
        <div className="stat-card stat-card-dual">
          <div className="stat-top">
            <span className="eyebrow">Blueprint process</span>
            <span className="stat-icon">
              <Icon name="cpu" size={17} />
            </span>
          </div>
          <div className="dual-metrics">
            <div className="dual-metric">
              <span className="dual-label">CPU</span>
              {cpuUnavailable ? <span className="stat-unavailable sm">Unavailable</span> : <span className="dual-value">{fmtPercent(data.cpu_percent)}</span>}
            </div>
            <div className="dual-metric">
              <span className="dual-label">Memory</span>
              {memUnavailable ? <span className="stat-unavailable sm">Unavailable</span> : <span className="dual-value">{fmtMemoryMb(data.memory_mb)}</span>}
            </div>
          </div>
          <div className="stat-sub">
            {data.availability.cpu_memory
              ? 'Host metrics as sampled by the Blueprint process.'
              : 'Host metrics are not exposed in this environment — shown as Unavailable, never estimated.'}
          </div>
        </div>
      </div>

      <div className="grid grid-overview">
        <div className="col-span-2 stack">
          <Card
            eyebrow="Supervised processes"
            title="Service health"
            actions={
              <>
                <span className="meta-stamp">{healthyCount(data.services)} of {data.services.length} healthy</span>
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

          <Card
            eyebrow="Operations"
            title="Recent activity"
            actions={<span className="meta-stamp">{data.recent_activity.length} {data.recent_activity.length === 1 ? 'event' : 'events'}</span>}
          >
            {data.recent_activity.length === 0 ? (
              <EmptyState compact icon="activity" title="No recent activity" hint="Blueprint has not recorded any operational events yet." />
            ) : (
              <ol className="activity-list">
                {data.recent_activity.slice(0, 10).map((a, i) => (
                  <li className="activity-item" key={`${a.ts_ms}-${i}`}>
                    <span className="activity-rail" aria-hidden="true">
                      <span className="activity-dot" />
                    </span>
                    <div className="activity-main">
                      <div className="activity-top">
                        <Pill tone="muted" mono className="activity-kind">
                          {titleCase(a.kind || 'event')}
                        </Pill>
                        <span className="activity-msg">{a.message}</span>
                      </div>
                      <time className="activity-time" dateTime={new Date(a.ts_ms).toISOString()} title={fmtDateTime(a.ts_ms)}>
                        {fmtRelative(a.ts_ms)} · {fmtDateTime(a.ts_ms)}
                      </time>
                    </div>
                  </li>
                ))}
              </ol>
            )}
          </Card>

          <Card
            eyebrow="Security"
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
        </div>

        <div className="stack">
          <Card eyebrow="Release" title="Build & data">
            <dl className="kv">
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
                <dd>{data.build.verified_tag ? <span className="verified-tag" title={data.build.verified_tag}><Pill tone="gold" icon="shield">{data.build.verified_tag}</Pill></span> : <Pill tone="muted">Unverified</Pill>}</dd>
              </div>
              <div className="kv-row">
                <dt>Dataset</dt>
                <dd>
                  <span className="mono">{fmtNumber(data.dataset.files, true)}</span> files · <span className="mono">{fmtNumber(data.dataset.task_count, true)}</span> tasks
                  <div className="kv-sub">Source: {data.dataset.source || '—'}</div>
                </dd>
              </div>
            </dl>
          </Card>

          <Card
            eyebrow="Capture"
            title="Recorder"
            actions={<Pill tone={data.recorder.healthy ? 'ok' : 'danger'} dot>{data.recorder.healthy ? 'Healthy' : 'Unhealthy'}</Pill>}
          >
            <dl className="kv">
              <div className="kv-row">
                <dt>Capture files</dt>
                <dd className="mono">{fmtNumber(data.recorder.capture_files, true)}</dd>
              </div>
              <div className="kv-row">
                <dt>Latest capture</dt>
                <dd>
                  {data.recorder.latest_capture === null || data.recorder.latest_capture === '' || data.recorder.latest_capture === undefined ? (
                    <span className="dv-empty">No capture recorded</span>
                  ) : (
                    <span className="mono break-all">{text(data.recorder.latest_capture)}</span>
                  )}
                </dd>
              </div>
            </dl>
          </Card>

          <Card eyebrow="Safety net" title="Last backup">
            {backupUnavailable ? (
              <div className="unavailable-block">
                <span className="stat-unavailable sm">Unavailable</span>
                <p>
                  {data.availability.last_backup
                    ? 'No backup is currently recorded.'
                    : 'Backup status is not exposed by this backend — shown as Unavailable.'}
                </p>
              </div>
            ) : data.last_backup ? (
              <dl className="kv">
                <div className="kv-row">
                  <dt>Name</dt>
                  <dd className="mono break-all">{data.last_backup.name}</dd>
                </div>
                <div className="kv-row">
                  <dt>Created</dt>
                  <dd>
                    {fmtDateTime(data.last_backup.created_at_ms)} <span className="kv-sub">{fmtRelative(data.last_backup.created_at_ms)}</span>
                  </dd>
                </div>
              </dl>
            ) : null}
            <a className="btn btn-sm btn-ghost card-link" href="#/archive">
              Open Archive <Icon name="arrowRight" size={14} />
            </a>
          </Card>

          <Card eyebrow="Availability" title="Maintenance">
            <div className="maintenance-row">
              <Pill tone={maintenance.enabled ? 'warn' : 'muted'} dot>
                {maintenance.enabled ? 'Enabled' : 'Disabled'}
              </Pill>
              <span className="maintenance-msg">{maintenance.enabled ? maintenance.message || 'No maintenance message provided.' : 'Normal operation. No maintenance window is active.'}</span>
            </div>
          </Card>
        </div>
      </div>
    </>
  );
}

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
              <td className="nowrap" title={fmtDateTime(e.ts_ms)}>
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
  const stats = useMemo(() => [0, 1, 2, 3], []);
  return (
    <div aria-hidden="true">
      <div className="stat-grid">
        {stats.map((i) => (
          <div className="stat-card" key={i}>
            <Skeleton className="sk-w-30 sk-h-10" />
            <Skeleton className="sk-w-50 sk-h-32 sk-mt" />
            <Skeleton className="sk-w-70 sk-mt" />
          </div>
        ))}
      </div>
      <div className="grid grid-overview">
        <div className="col-span-2 stack">
          <div className="card">
            <Skeleton className="sk-w-25 sk-h-16" />
            <div className="stack-sm sk-mt-lg">
              <Skeleton className="sk-h-40" />
              <Skeleton className="sk-h-40" />
              <Skeleton className="sk-h-40" />
            </div>
          </div>
          <div className="card">
            <Skeleton className="sk-w-25 sk-h-16" />
            <div className="stack-sm sk-mt-lg">
              <Skeleton className="sk-h-12" />
              <Skeleton className="sk-h-12" />
              <Skeleton className="sk-h-12" />
              <Skeleton className="sk-h-12" />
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
              <Skeleton className="sk-h-12" />
            </div>
          </div>
          <div className="card">
            <Skeleton className="sk-w-30 sk-h-16" />
            <Skeleton className="sk-h-12 sk-mt" />
            <Skeleton className="sk-h-12 sk-mt" />
          </div>
        </div>
      </div>
    </div>
  );
}

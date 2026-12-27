import { useMemo, useState } from 'react';
import { api, toApiError } from '../api';
import { useAsync, useInterval } from '../hooks';
import { normalizeBuilds, normalizeServices } from '../normalize';
import type { BuildsInfo, ServiceStatus } from '../types';
import { isAdminRole, useCapability, useSession } from '../session';
import { cx, fmtRelative, shortSha, toNum } from '../format';
import { Icon } from '../components/Icons';
import type { IconName } from '../components/Icons';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { DataValue } from '../components/DataValue';
import { useToast } from '../components/Toast';
import {
  CapabilityNotice,
  CopyButton,
  EmptyState,
  ErrorState,
  InlineAlert,
  PageHeader,
  Pill,
  SkeletonRows,
} from '../components/ui';

type ServiceAction = 'start' | 'stop' | 'restart';

/* Deterministic number/date formatting: comma thousands, dot decimals, 24h time. */
const EN_INT = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 });
const EN_NUM = new Intl.NumberFormat('en-US', { maximumFractionDigits: 2 });

function fmtNumber(value: unknown, integer = false): string {
  const n = toNum(value);
  if (n === null) return '—';
  return integer ? EN_INT.format(n) : EN_NUM.format(n);
}

function fmtDateTime(value: unknown): string {
  const n = toNum(value);
  if (n === null) return '—';
  const d = new Date(n);
  if (Number.isNaN(d.getTime())) return '—';
  const p = (v: number) => String(v).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

interface ServiceDialogState {
  svc: ServiceStatus;
  action: ServiceAction;
}

const CONTROLLABLE_IDS = new Set(['game_gateway', 'recorder_gateway']);
const EMPTY_SERVICES: ServiceStatus[] = [];

interface ProcessGroup {
  id: string;
  title: string;
  subtitle: string;
  icon: IconName;
  services: ServiceStatus[];
  /** Shared PID when every running service in the group reports the same owner. */
  sharedPid: number | null;
  dependency: { hint: string; met: boolean | null } | null;
}

function sameProcessPid(list: ServiceStatus[]): number | null {
  const pids = list.filter((s) => s.healthy && s.pid !== null).map((s) => s.pid as number);
  if (pids.length < 2) return null;
  const first = pids[0];
  return pids.every((p) => p === first) ? first : null;
}

function buildProcessGroups(services: ServiceStatus[]): { groups: ProcessGroup[]; groupOf: Map<string, ProcessGroup> } {
  const byId = new Map(services.map((s) => [s.id, s]));
  const known = new Set(['game_gateway', 'game_directory', 'recorder_gateway', 'recorder_http']);
  const gameServices = ['game_gateway', 'game_directory']
    .map((id) => byId.get(id))
    .filter((s): s is ServiceStatus => Boolean(s));
  const recorderServices = ['recorder_gateway', 'recorder_http']
    .map((id) => byId.get(id))
    .filter((s): s is ServiceStatus => Boolean(s));
  const others = services.filter((s) => !known.has(s.id));
  const gameGateway = byId.get('game_gateway');

  const groups: ProcessGroup[] = [];
  if (gameServices.length > 0) {
    groups.push({
      id: 'game-process',
      title: 'Game server process',
      subtitle: 'Game Gateway and Game Directory HTTP run together in one process; Blueprint controls it through game_gateway.',
      icon: 'server',
      services: gameServices,
      sharedPid: sameProcessPid(gameServices),
      dependency: null,
    });
  }
  if (recorderServices.length > 0) {
    groups.push({
      id: 'recorder-process',
      title: 'Recorder proxy process',
      subtitle: 'Recorder Gateway and Recorder HTTP run in one process. The recorder proxy depends on the Game Gateway.',
      icon: 'activity',
      services: recorderServices,
      sharedPid: sameProcessPid(recorderServices),
      dependency: {
        hint: 'Recorder Gateway proxies the game gateway and expects it to be running.',
        met: gameGateway ? gameGateway.healthy : null,
      },
    });
  }
  if (others.length > 0) {
    groups.push({
      id: 'other-services',
      title: 'Other reported services',
      subtitle: 'Reported by the services endpoint. Blueprint shows status only and offers no lifecycle controls.',
      icon: 'grid',
      services: others,
      sharedPid: sameProcessPid(others),
      dependency: null,
    });
  }
  const groupOf = new Map<string, ProcessGroup>();
  for (const g of groups) for (const s of g.services) groupOf.set(s.id, g);
  return { groups, groupOf };
}

function groupPidLabel(group: ProcessGroup): string {
  if (group.sharedPid !== null) return `Shared PID ${group.sharedPid}`;
  const pid = group.services.find((s) => s.pid !== null)?.pid ?? null;
  return pid !== null ? `PID ${pid}` : 'PID not reported';
}

function ProcessGroupCard({
  group,
  lockReason,
  onAction,
}: {
  group: ProcessGroup;
  lockReason: string | null;
  onAction: (svc: ServiceStatus, action: ServiceAction) => void;
}) {
  const running = group.services.filter((s) => s.healthy).length;
  const dependencyStopped = group.dependency?.met === false && running > 0;
  return (
    <section className="ops-proc" aria-label={group.title}>
      <header className="ops-proc-head">
        <div className="ops-proc-head-main">
          <div className="ops-proc-title">
            <span className="ops-proc-icon" aria-hidden="true">
              <Icon name={group.icon} size={15} />
            </span>
            <h3>{group.title}</h3>
          </div>
          <p className="ops-proc-sub">{group.subtitle}</p>
        </div>
        <div className="ops-proc-tags">
          <span
            className="ops-chip"
            title={
              group.sharedPid !== null
                ? 'The running services in this group report the same owning PID.'
                : 'Owning PID reported by the service list; absent when the process is stopped or probing is disabled.'
            }
          >
            <span className="ops-chip-label">Process</span>
            <span className="ops-chip-value mono">{groupPidLabel(group)}</span>
          </span>
          {group.dependency ? (
            group.dependency.met === true ? (
              <span className="ops-ribbon is-ok" title={group.dependency.hint}>
                Game Gateway up
              </span>
            ) : group.dependency.met === false ? (
              <span className="ops-ribbon is-warn" title={group.dependency.hint}>
                Game Gateway stopped
              </span>
            ) : (
              <span className="ops-ribbon is-muted" title={group.dependency.hint}>
                Dependency unknown
              </span>
            )
          ) : null}
        </div>
      </header>
      {dependencyStopped ? (
        <p className="ops-proc-note">
          <Icon name="alertTriangle" size={13} /> Recorder service is reported while the Game Gateway is stopped; the recorder proxy depends on the game gateway.
        </p>
      ) : null}
      <div className="ops-proc-svcs">
        {group.services.map((svc) => {
          const controllable = CONTROLLABLE_IDS.has(svc.id);
          const siblingLabels = group.services.filter((o) => o.id !== svc.id).map((o) => o.label);
          const sharedWith = group.sharedPid !== null && svc.pid === group.sharedPid ? siblingLabels : [];
          const ownership = controllable ? 'Blueprint-managed' : siblingLabels.length > 0 ? 'Shares process' : 'Status only';
          const impactNote = controllable
            ? svc.id === 'game_gateway'
              ? 'Stop / Restart act on the shared process incl. Game Directory HTTP.'
              : 'Stop / Restart act on the recorder proxy process incl. Recorder HTTP.'
            : null;
          return (
            <div className="ops-proc-svc" key={svc.id}>
              <div className="ops-proc-main">
                <div className="ops-proc-name-line">
                  <span className="ops-proc-name">{svc.label}</span>
                  <span className="ops-proc-id mono">{svc.id}</span>
                </div>
                <div className="ops-proc-detail">
                  <DataValue value={svc.detail} empty="—" />
                </div>
                {sharedWith.length > 0 ? (
                  <div className="ops-proc-shared">
                    Shares PID {svc.pid} with {sharedWith.join(' and ')}
                  </div>
                ) : null}
              </div>
              <div className="ops-proc-status">
                <span className={cx('ops-ribbon', svc.healthy ? 'is-ok' : 'is-bad')}>{svc.healthy ? 'Running' : 'Stopped'}</span>
              </div>
              <dl className="ops-proc-facts">
                <div>
                  <dt>Port</dt>
                  <dd className="mono">{svc.port !== null ? svc.port : '—'}</dd>
                </div>
                <div>
                  <dt>PID</dt>
                  <dd className="mono">{svc.pid !== null ? svc.pid : '—'}</dd>
                </div>
                <div>
                  <dt>Ownership</dt>
                  <dd>{ownership}</dd>
                </div>
              </dl>
              {controllable ? (
                <div className="ops-proc-actions" role="group" aria-label={`${svc.label} controls`}>
                  <span className="ops-proc-impact" title={impactNote ?? undefined}>
                    <Icon name="info" size={12} /> {impactNote}
                  </span>
                  <span className="ops-proc-buttons">
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => onAction(svc, 'start')}
                      disabled={lockReason !== null || svc.healthy}
                      title={lockReason ?? (svc.healthy ? 'Service is already running.' : `Start ${svc.label}`)}
                    >
                      <Icon name="play" size={14} />
                      Start
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm btn-danger-ghost"
                      onClick={() => onAction(svc, 'stop')}
                      disabled={lockReason !== null || !svc.healthy}
                      title={lockReason ?? (!svc.healthy ? 'Service is not running.' : `Stop ${svc.label}`)}
                    >
                      <Icon name="stop" size={14} />
                      Stop
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => onAction(svc, 'restart')}
                      disabled={lockReason !== null}
                      title={lockReason ?? `Restart ${svc.label}`}
                    >
                      <Icon name="restart" size={14} />
                      Restart
                    </button>
                  </span>
                </div>
              ) : (
                <div className="ops-proc-actions">
                  <span className="ops-status-only" title="Status only — not supervised by Blueprint and cannot be controlled from here.">
                    {siblingLabels.length > 0 ? 'Follows shared process' : 'Status only'}
                  </span>
                </div>
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}

export function ServicesPage() {
  const { user, openDevMode } = useSession();
  const admin = isAdminRole(user.role);
  const devOn = user.developer_mode;
  const { feature: controlFeature, blocked: controlBlocked } = useCapability('service_control');

  const servicesState = useAsync<ServiceStatus[]>((signal) => api<unknown>('/api/services', { signal }).then(normalizeServices), []);
  const buildsState = useAsync<BuildsInfo>((signal) => api<unknown>('/api/builds', { signal }).then(normalizeBuilds), []);
  useInterval(() => servicesState.reload(true), 8000);

  const [dialog, setDialog] = useState<ServiceDialogState | null>(null);

  const services = servicesState.data ?? EMPTY_SERVICES;
  const builds = buildsState.data;
  const { groups, groupOf } = useMemo(() => buildProcessGroups(services), [services]);

  const lockReason = controlBlocked
    ? `Service control is unavailable: ${controlFeature?.note || 'the backend reports the capability as unavailable'}`
    : !admin
      ? 'Service controls require an owner or admin role.'
      : !devOn
        ? 'Enable Developer Mode to control services.'
        : null;

  const refresh = () => {
    servicesState.reload(true);
    buildsState.reload(true);
  };

  const buildsMatch =
    builds && builds.current_binary_sha256 && builds.verified_baseline_binary_sha256
      ? builds.current_binary_sha256.trim().toLowerCase() === builds.verified_baseline_binary_sha256.trim().toLowerCase()
      : null;

  const runningCount = services.filter((s) => s.healthy).length;
  const controllableCount = services.filter((s) => CONTROLLABLE_IDS.has(s.id)).length;
  const gameGroup = groups.find((g) => g.id === 'game-process') ?? null;
  const recorderGroup = groups.find((g) => g.id === 'recorder-process') ?? null;
  const gameGatewayStatus = services.find((s) => s.id === 'game_gateway') ?? null;
  const recorderGatewayStatus = services.find((s) => s.id === 'recorder_gateway') ?? null;
  const anyGatewayRunning = Boolean((gameGatewayStatus && gameGatewayStatus.healthy) || (recorderGatewayStatus && recorderGatewayStatus.healthy));

  const bandTone = servicesState.error && !servicesState.data ? 'is-warn' : services.length === 0 ? 'is-idle' : runningCount === services.length ? 'is-ok' : 'is-warn';
  const bandTitle =
    servicesState.loading && !servicesState.data
      ? 'Reading process status…'
      : servicesState.error && !servicesState.data
        ? 'Process status unavailable'
        : services.length === 0
          ? 'No services reported'
          : `${runningCount} of ${services.length} services running`;

  const dialogGroup = dialog ? groupOf.get(dialog.svc.id) ?? null : null;
  const dialogSharedWith = dialog && dialogGroup ? dialogGroup.services.filter((s) => s.id !== dialog.svc.id).map((s) => s.label) : [];

  return (
    <div className="services-page">
      <PageHeader
        eyebrow={undefined}
        title="Services & Builds"
        description="Process ownership, supervised lifecycle controls and the build baseline Blueprint was verified against."
        actions={
          <button type="button" className="btn btn-sm" onClick={refresh} disabled={servicesState.loading || buildsState.loading}>
            <Icon name="refresh" size={15} />
            {servicesState.loading || buildsState.loading ? 'Refreshing…' : 'Refresh'}
          </button>
        }
      />

      <CapabilityNotice id="service_control" />
      <CapabilityNotice id="builds" />

      {controlBlocked ? (
        <InlineAlert tone="warn" icon="ban" title="Service control is unavailable in this build">
          {controlFeature?.note || 'The backend reports service_control as unavailable. Lifecycle controls are disabled.'}
        </InlineAlert>
      ) : !admin ? (
        <InlineAlert tone="info" icon="lock" title="Controls locked">
          Starting, stopping or restarting services requires an owner or admin role with Developer Mode. You can still inspect service status and build information.
        </InlineAlert>
      ) : !devOn ? (
        <InlineAlert
          tone="gold"
          icon="key"
          title="Developer Mode is required for service controls"
          actions={
            <button type="button" className="btn btn-sm" onClick={() => openDevMode(true)}>
              Enable Developer Mode
            </button>
          }
        >
          Re-enter your password to unlock Start / Stop / Restart for this session.
        </InlineAlert>
      ) : (
        <InlineAlert tone="ok" icon="key" compact>
          Developer Mode is active. Service actions show a confirmation step and are written to the audit log.
        </InlineAlert>
      )}

      <section className="ops-band" aria-label="Service ownership summary">
        <span className="ops-band-corner is-tr mono">
          {servicesState.loadedAt ? `UPDATED ${fmtRelative(servicesState.loadedAt)}` : 'UPDATED —'}
        </span>
        <div className="ops-band-main">
          <span className={cx('ops-band-dot', bandTone)} aria-hidden="true" />
          <div className="ops-band-text">
            <div className="ops-band-title">{bandTitle}</div>
            <div className="ops-band-sub">
              Blueprint supervises the shared game server process and the recorder proxy; other reported services are status only.
            </div>
          </div>
        </div>
        <div className="ops-band-chips">
          <span className="ops-chip">
            <span className="ops-chip-label">Running</span>
            <span className="ops-chip-value mono">
              {servicesState.data ? `${runningCount}/${services.length}` : '…'}
            </span>
          </span>
          <span className="ops-chip" title="Owning PID of the game server process shared by Game Gateway and Game Directory HTTP">
            <span className="ops-chip-label">Game process</span>
            <span className="ops-chip-value mono">{gameGroup ? groupPidLabel(gameGroup) : '—'}</span>
          </span>
          <span className="ops-chip" title="Owning PID of the recorder proxy process">
            <span className="ops-chip-label">Recorder process</span>
            <span className="ops-chip-value mono">{recorderGroup ? groupPidLabel(recorderGroup) : '—'}</span>
          </span>
          <span className="ops-chip" title="Only services listed here expose Start / Stop / Restart">
            <span className="ops-chip-label">Controlled</span>
            <span className="ops-chip-value mono">{servicesState.data ? fmtNumber(controllableCount) : '…'}</span>
          </span>
          <span className={cx('ops-chip', lockReason ? 'is-warn' : 'is-ok')}>
            <span className="ops-chip-label">Controls</span>
            <span className="ops-chip-value">{lockReason ? 'Locked' : 'Unlocked'}</span>
          </span>
          <span className={cx('ops-chip', devOn ? 'is-ok' : 'is-warn')} title="Developer Mode state for this session">
            <span className="ops-chip-label">Dev Mode</span>
            <span className="ops-chip-value">{devOn ? 'On' : 'Off'}</span>
          </span>
        </div>
      </section>

      <section className="ops-section" aria-labelledby="services-processes-heading">
        <div className="ops-section-head">
          <h2 id="services-processes-heading">Owned processes</h2>
          <div className="ops-section-meta">
            {servicesState.loading ? (
              <span>
                <span className="spinner spinner-inline" aria-hidden="true" /> refreshing…
              </span>
            ) : servicesState.loadedAt ? (
              <span>Auto-refresh every 8 s</span>
            ) : null}
          </div>
        </div>

        <div className={cx('ops-control-bar', lockReason ? 'is-locked' : 'is-unlocked')}>
          <span className="ops-control-state">
            <Icon name={devOn ? 'key' : 'lock'} size={13} />
            Developer Mode: <strong>{devOn ? 'On' : 'Off'}</strong>
            <span aria-hidden="true"> · </span>
            Controls: <strong>{lockReason ? 'Locked' : 'Unlocked'}</strong>
          </span>
          <span className="ops-control-reason">
            {lockReason ?? 'Owner/admin session with Developer Mode — Start / Stop / Restart require typed confirmation and are audited.'}
          </span>
        </div>

        {servicesState.loading && !servicesState.data ? (
          <SkeletonRows rows={4} />
        ) : servicesState.error && !servicesState.data ? (
          <ErrorState error={servicesState.error} onRetry={() => servicesState.reload(false)} title="Could not load service status" />
        ) : services.length === 0 ? (
          <div className="ops-empty-panel">
            <EmptyState compact icon="server" title="No services reported" hint="The services endpoint returned an empty list." />
          </div>
        ) : (
          <>
            {servicesState.error ? (
              <InlineAlert tone="warn" compact>
                Status refresh failed — showing the last snapshot: {servicesState.error.message}
              </InlineAlert>
            ) : null}
            <div className="ops-proc-grid">
              {groups.map((group) => (
                <ProcessGroupCard
                  key={group.id}
                  group={group}
                  lockReason={lockReason}
                  onAction={(svc, action) => setDialog({ svc, action })}
                />
              ))}
            </div>
            {lockReason ? (
              <p className="fine-print svc-lock-note">
                <Icon name="lock" size={13} /> {lockReason}
              </p>
            ) : null}
            <p className="ops-fine-note">
              <Icon name="shield" size={13} /> Ownership check: before any stop or restart Blueprint inspects the port owner and refuses PIDs whose executable does not match
              its configured repository binary.
            </p>
          </>
        )}
      </section>

      <div className="ops-builds-grid">
        <section className="ops-panel" aria-labelledby="services-build-heading">
          <header className="ops-panel-head">
            <div>
              <h2 id="services-build-heading">Build posture</h2>
              <p className="ops-panel-sub">Binary hashes and the verified baseline this Blueprint build was tested against.</p>
            </div>
          </header>
          <div className="ops-panel-body">
            {buildsState.loading && !builds ? (
              <SkeletonRows rows={5} />
            ) : buildsState.error && !builds ? (
              <ErrorState error={buildsState.error} onRetry={() => buildsState.reload(false)} title="Could not load build information" />
            ) : builds ? (
              <div className="stack-sm">
                {buildsState.error ? (
                  <InlineAlert tone="warn" compact>
                    Build info refresh failed — showing the last snapshot: {buildsState.error.message}
                  </InlineAlert>
                ) : null}

                <div className="pill-row">
                  {builds.verified_tag ? (
                    <Pill tone="gold" icon="shield">
                      Verified tag · <span className="mono">{builds.verified_tag}</span>
                    </Pill>
                  ) : (
                    <Pill tone="muted">No verified tag recorded</Pill>
                  )}
                  <Pill tone={builds.deployment_supported ? 'info' : 'muted'} icon="info">
                    Deployment: {builds.deployment_supported ? 'supported' : 'not supported'}
                  </Pill>
                </div>

                <div className="ops-build-compare">
                  <div className="ops-build-col">
                    <span className="ops-build-label">Current binary SHA-256</span>
                    {builds.current_binary_sha256 ? (
                      <span className="hash-cell">
                        <span className="mono hash-text" title={builds.current_binary_sha256}>
                          {shortSha(builds.current_binary_sha256, 24)}
                        </span>
                        <CopyButton value={builds.current_binary_sha256} label="current binary SHA-256" />
                      </span>
                    ) : (
                      <span className="dv-empty">—</span>
                    )}
                  </div>
                  <div className="ops-build-match" aria-hidden="true">
                    {buildsMatch === true ? (
                      <span className="ops-ribbon is-ok">
                        <Icon name="check" size={11} />
                        Match
                      </span>
                    ) : buildsMatch === false ? (
                      <span className="ops-ribbon is-warn">
                        <Icon name="alertTriangle" size={11} />
                        Differs
                      </span>
                    ) : (
                      <span className="ops-ribbon is-muted">No baseline</span>
                    )}
                  </div>
                  <div className="ops-build-col">
                    <span className="ops-build-label">Verified baseline SHA-256</span>
                    {builds.verified_baseline_binary_sha256 ? (
                      <span className="hash-cell">
                        <span className="mono hash-text" title={builds.verified_baseline_binary_sha256}>
                          {shortSha(builds.verified_baseline_binary_sha256, 24)}
                        </span>
                        <CopyButton value={builds.verified_baseline_binary_sha256} label="verified baseline SHA-256" />
                      </span>
                    ) : (
                      <span className="dv-empty">—</span>
                    )}
                  </div>
                </div>

                {!builds.deployment_supported ? (
                  <InlineAlert tone="info" icon="info" compact title="Deployment & rollback are not supported in this build">
                    {builds.note || 'Deploying or rolling back binaries is planned for a later phase. Blueprint reports deployment as unavailable rather than offering controls it cannot honour.'}
                  </InlineAlert>
                ) : (
                  <InlineAlert tone="info" icon="info" compact>
                    {builds.note || 'The server reports deployment support. Deployment workflows are still managed outside Blueprint in this phase.'}
                  </InlineAlert>
                )}
              </div>
            ) : null}
          </div>
        </section>

        <div className="stack">
          <section className="ops-panel" aria-labelledby="services-gateway-heading">
            <header className="ops-panel-head">
              <div>
                <h2 id="services-gateway-heading">Gateway posture</h2>
                <p className="ops-panel-sub">Offline save operations need both gateways stopped.</p>
              </div>
            </header>
            <div className="ops-panel-body">
              {services.length > 0 ? (
                <ul className="ops-gw-list">
                  {services.map((s) => (
                    <li className="ops-gw-row" key={s.id}>
                      <span className="ops-gw-name">
                        <span className={cx('ops-dot', s.healthy ? 'is-ok' : 'is-bad')} aria-hidden="true" />
                        <span>{s.label}</span>
                      </span>
                      <span className={cx('ops-ribbon', s.healthy ? 'is-ok' : 'is-bad')}>{s.healthy ? 'Running' : 'Stopped'}</span>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="muted-text small">Service states are not available yet.</p>
              )}
              <p className="ops-fine-note">
                <Icon name="info" size={13} /> Direct save edits and Archive clone/restore are refused while either the game gateway or the recorder gateway is running.
              </p>
              <p className={cx('ops-gw-nav-note', !anyGatewayRunning && services.length > 0 && 'is-ok')}>
                {services.length === 0 ? (
                  <>
                    <Icon name="info" size={12} /> Opening Archive is read-only navigation and always available; mutation controls depend on live gateway status.
                  </>
                ) : anyGatewayRunning ? (
                  <>
                    <Icon name="lock" size={12} /> Archive opens read-only while a gateway is running — clone and restore stay locked until both gateways are stopped.
                  </>
                ) : (
                  <>
                    <Icon name="check" size={12} /> Both gateways stopped — Archive clone and restore are available.
                  </>
                )}
              </p>
              <a className="btn btn-sm ops-nav-link" href="#/archive">
                Open Archive
                {anyGatewayRunning ? <span className="ops-nav-hint">read-only</span> : null}
                <Icon name="arrowRight" size={14} />
              </a>
            </div>
          </section>

          <details className="ops-details ops-safeguards">
            <summary>
              <Icon name="shield" size={14} />
              How service control and ownership are enforced
            </summary>
            <ul className="ops-details-list">
              <li>
                Only services with IDs <code className="mono">game_gateway</code> and <code className="mono">recorder_gateway</code> expose lifecycle controls.
              </li>
              <li>Blueprint refuses to touch processes it does not own or ports that belong to unrelated programs.</li>
              <li>
                Each action requires an owner/admin session, Developer Mode and a typed confirmation token (<code className="mono">START</code>,{' '}
                <code className="mono">STOP</code> or <code className="mono">RESTART</code>).
              </li>
              <li>
                Stopping the game gateway disconnects online players and stops its shared process, including Game Directory HTTP; offline-only save operations require both gateways
                stopped.
              </li>
              <li>Every control action is written to the audit log with the acting administrator and the target service.</li>
            </ul>
          </details>
        </div>
      </div>

      {builds ? (
        <section className="ops-panel ops-binaries-panel" aria-labelledby="services-binaries-heading">
          <header className="ops-panel-head">
            <div className="ops-panel-head-row">
              <div>
                <h2 id="services-binaries-heading">Available binaries</h2>
                <p className="ops-panel-sub">Candidate binaries scanned from the repository build output; hashes are read-only evidence.</p>
              </div>
              <span className="ops-count">{builds.available_binaries.length}</span>
            </div>
          </header>
          <div className="ops-panel-body">
            {builds.available_binaries.length === 0 ? (
              <p className="muted-text small">No candidate binaries are listed.</p>
            ) : (
              <div className="ops-table-wrap ops-binaries-table">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Path</th>
                      <th scope="col">SHA-256</th>
                      <th scope="col">Modified</th>
                    </tr>
                  </thead>
                  <tbody>
                    {builds.available_binaries.map((b, i) => (
                      <tr key={`${b.path}-${i}`}>
                        <td className="mono break-all">{b.path || '—'}</td>
                        <td>
                          {b.sha256 ? (
                            <span className="hash-cell">
                              <span className="mono hash-text" title={b.sha256}>
                                {shortSha(b.sha256, 16)}
                              </span>
                              <CopyButton value={b.sha256} label="binary SHA-256" />
                            </span>
                          ) : (
                            <span className="dv-empty">—</span>
                          )}
                        </td>
                        <td className="nowrap" title={b.modified_ms ? fmtDateTime(b.modified_ms) : undefined}>
                          {b.modified_ms ? fmtRelative(b.modified_ms) : '—'}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </section>
      ) : null}

      {dialog ? (
        <ServiceActionDialog
          svc={dialog.svc}
          action={dialog.action}
          sharedWith={dialogSharedWith}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            servicesState.reload(true);
            buildsState.reload(true);
          }}
        />
      ) : null}
    </div>
  );
}

function ServiceActionDialog({
  svc,
  action,
  sharedWith,
  onClose,
  onDone,
}: {
  svc: ServiceStatus;
  action: ServiceAction;
  sharedWith: string[];
  onClose: () => void;
  onDone: () => void;
}) {
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const confirmWord = action.toUpperCase();
  const verb = action === 'start' ? 'Start' : action === 'stop' ? 'Stop' : 'Restart';
  const isGame = svc.id === 'game_gateway';
  const isRecorder = svc.id === 'recorder_gateway';
  const sharedNote = sharedWith.length > 0 ? sharedWith.join(' and ') : null;

  const effect =
    action === 'start'
      ? isGame
        ? `${svc.label} will start the shared game server process${sharedNote ? `, restoring ${sharedNote}` : ''}${
            svc.port !== null ? ` on port ${svc.port}` : ''
          }.`
        : `${svc.label} will be started${svc.port !== null ? ` on port ${svc.port}` : ''} and begin accepting connections.${
            isRecorder ? ' The Game Gateway should be running first; the recorder proxy depends on it.' : ''
          }`
      : action === 'stop'
        ? isGame
          ? `${svc.label} will be stopped. This terminates the shared game server process${
              sharedNote ? `, so ${sharedNote} also stops` : ''
            }, and connected players are disconnected until it is started again.`
          : isRecorder
            ? `${svc.label} will be stopped and the recorder proxy will stop accepting connections. The Game Gateway keeps running.`
            : `${svc.label} will be stopped. Connected players are disconnected and new connections fail until the service is started again.`
        : isGame
          ? `${svc.label} will be stopped and started again. ${sharedNote ? `${sharedNote} restarts with it, and ` : ''}connected players are briefly disconnected while it restarts.`
          : isRecorder
            ? `${svc.label} will be stopped and started again. The recorder proxy briefly stops accepting connections; the Game Gateway is not restarted.`
            : `${svc.label} will be stopped and started again. Connected players are briefly disconnected while it restarts.`;

  const submit = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await api<unknown>(`/api/services/${encodeURIComponent(svc.id)}/${action}`, { method: 'POST', body: { confirm: confirmWord } });
      toast.push(
        `${svc.label} (${svc.id}) ${action === 'stop' ? 'was stopped' : action === 'start' ? 'was started' : 'is restarting'}. The action was logged to the audit trail.`,
        'ok',
        `${verb} requested`,
      );
      onDone();
    } catch (err) {
      setError(toApiError(err).message);
      setBusy(false);
    }
  };

  return (
    <ConfirmDialog
      open
      title={`${verb} ${svc.label}?`}
      tone={action === 'stop' ? 'danger' : 'default'}
      confirmWord={confirmWord}
      confirmLabel={`${verb} service`}
      busy={busy}
      error={error}
      onCancel={() => {
        if (!busy) onClose();
      }}
      onConfirm={() => void submit()}
      size="md"
    >
      <div className="stack-sm">
        <InlineAlert tone={action === 'stop' ? 'danger' : 'info'} compact icon={action === 'stop' ? 'alertTriangle' : 'server'} title="Expected impact">
          {effect}
        </InlineAlert>
        <dl className="kv kv-compact">
          <div className="kv-row">
            <dt>Service</dt>
            <dd>
              {svc.label} <span className="mono muted-text">({svc.id})</span>
            </dd>
          </div>
          <div className="kv-row">
            <dt>Current state</dt>
            <dd>
              <Pill tone={svc.healthy ? 'ok' : 'danger'} dot>
                {svc.healthy ? 'Running' : 'Stopped'}
              </Pill>
            </dd>
          </div>
          <div className="kv-row">
            <dt>Port</dt>
            <dd className="mono">{svc.port !== null ? svc.port : '—'}</dd>
          </div>
          <div className="kv-row">
            <dt>Owned PID</dt>
            <dd className="mono">{svc.pid !== null ? svc.pid : '—'}</dd>
          </div>
          {sharedNote ? (
            <div className="kv-row">
              <dt>Shared process</dt>
              <dd>
                Also serves {sharedNote}
                {svc.pid !== null ? <span className="mono muted-text"> · PID {svc.pid}</span> : null}
              </dd>
            </div>
          ) : null}
          {isRecorder ? (
            <div className="kv-row">
              <dt>Dependency</dt>
              <dd>Depends on the Game Gateway; start it first.</dd>
            </div>
          ) : null}
        </dl>
        <p className="fine-print">
          Blueprint only touches processes started from this repository. If the port or PID belongs to another program the server refuses the action and reports why.
        </p>
      </div>
    </ConfirmDialog>
  );
}

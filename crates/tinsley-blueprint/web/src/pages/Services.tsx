import { useState } from 'react';
import { api, toApiError } from '../api';
import { useAsync, useInterval } from '../hooks';
import { normalizeBuilds, normalizeServices } from '../normalize';
import type { BuildsInfo, ServiceStatus } from '../types';
import { isAdminRole, useCapability, useSession } from '../session';
import { cx, fmtDateTime, fmtRelative, shortSha } from '../format';
import { Icon } from '../components/Icons';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { DataValue } from '../components/DataValue';
import { useToast } from '../components/Toast';
import {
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

type ServiceAction = 'start' | 'stop' | 'restart';

interface ServiceDialogState {
  svc: ServiceStatus;
  action: ServiceAction;
}

const CONTROLLABLE_IDS = new Set(['game_gateway', 'recorder_gateway']);

export function ServicesPage() {
  const { user, openDevMode } = useSession();
  const admin = isAdminRole(user.role);
  const devOn = user.developer_mode;
  const { feature: controlFeature, blocked: controlBlocked } = useCapability('service_control');

  const servicesState = useAsync<ServiceStatus[]>((signal) => api<unknown>('/api/services', { signal }).then(normalizeServices), []);
  const buildsState = useAsync<BuildsInfo>((signal) => api<unknown>('/api/builds', { signal }).then(normalizeBuilds), []);
  useInterval(() => servicesState.reload(true), 8000);

  const [dialog, setDialog] = useState<ServiceDialogState | null>(null);

  const services = servicesState.data ?? [];
  const builds = buildsState.data;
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

  return (
    <>
      <PageHeader
        eyebrow="Operations"
        title="Services & Builds"
        description="Controlled lifecycle for game services owned by this repository, plus the build posture Blueprint was verified against. Every start, stop and restart is confirmed, audited and scoped to owned processes."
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

      <Card
        eyebrow="Supervisor"
        title="Game services"
        actions={
          servicesState.loadedAt ? (
            <span className="meta-stamp">
              {servicesState.loading ? (
                <>
                  <span className="spinner spinner-inline" aria-hidden="true" /> refreshing…
                </>
              ) : (
                <>Updated {fmtRelative(servicesState.loadedAt)}</>
              )}
            </span>
          ) : null
        }
      >
        {servicesState.loading && !servicesState.data ? (
          <SkeletonRows rows={4} />
        ) : servicesState.error && !servicesState.data ? (
          <ErrorState error={servicesState.error} onRetry={() => servicesState.reload(false)} title="Could not load service status" />
        ) : services.length === 0 ? (
          <EmptyState compact icon="server" title="No services reported" hint="The services endpoint returned an empty list." />
        ) : (
          <>
            {servicesState.error ? (
              <InlineAlert tone="warn" compact>
                Status refresh failed — showing the last snapshot: {servicesState.error.message}
              </InlineAlert>
            ) : null}
            <div className="svc-cards">
              {services.map((svc) => {
                const controllable = CONTROLLABLE_IDS.has(svc.id);
                return (
                  <article className={cx('svc-card', svc.healthy ? 'is-ok' : 'is-bad')} key={svc.id}>
                    <div className="svc-card-head">
                      <div>
                        <h3 className="svc-card-title">{svc.label}</h3>
                        <div className="mono svc-card-id">{svc.id}</div>
                      </div>
                      <Pill tone={svc.healthy ? 'ok' : 'danger'} dot>
                        {svc.healthy ? 'Running' : 'Stopped'}
                      </Pill>
                    </div>

                    <dl className="kv kv-compact">
                      <div className="kv-row">
                        <dt>Port</dt>
                        <dd className="mono">{svc.port !== null ? svc.port : '—'}</dd>
                      </div>
                      <div className="kv-row">
                        <dt>PID</dt>
                        <dd className="mono">{svc.pid !== null ? svc.pid : '—'}</dd>
                      </div>
                      <div className="kv-row">
                        <dt>Detail</dt>
                        <dd>
                          <DataValue value={svc.detail} empty="—" />
                        </dd>
                      </div>
                    </dl>

                    {controllable ? (
                      <div className="svc-controls" role="group" aria-label={`${svc.label} controls`}>
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() => setDialog({ svc, action: 'start' })}
                          disabled={lockReason !== null || svc.healthy}
                          title={lockReason ?? (svc.healthy ? 'Service is already running.' : `Start ${svc.label}`)}
                        >
                          <Icon name="play" size={14} />
                          Start
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm btn-danger-ghost"
                          onClick={() => setDialog({ svc, action: 'stop' })}
                          disabled={lockReason !== null || !svc.healthy}
                          title={lockReason ?? (!svc.healthy ? 'Service is not running.' : `Stop ${svc.label}`)}
                        >
                          <Icon name="stop" size={14} />
                          Stop
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() => setDialog({ svc, action: 'restart' })}
                          disabled={lockReason !== null}
                          title={lockReason ?? `Restart ${svc.label}`}
                        >
                          <Icon name="restart" size={14} />
                          Restart
                        </button>
                      </div>
                    ) : (
                      <p className="fine-print">
                        <Icon name="info" size={13} /> Status only — this service is not supervised by Blueprint and cannot be controlled from here.
                      </p>
                    )}
                  </article>
                );
              })}
            </div>
            {lockReason ? (
              <p className="fine-print svc-lock-note">
                <Icon name="lock" size={13} /> {lockReason}
              </p>
            ) : null}
          </>
        )}
      </Card>

      <div className="grid grid-builds">
        <div className="col-span-2 stack">
          <Card eyebrow="Release" title="Build & binary verification">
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
                  {buildsMatch === true ? (
                    <Pill tone="ok" icon="check">
                      Current binary matches the verified baseline
                    </Pill>
                  ) : buildsMatch === false ? (
                    <Pill tone="warn" icon="alertTriangle">
                      Current binary differs from the verified baseline
                    </Pill>
                  ) : (
                    <Pill tone="muted">Baseline comparison unavailable</Pill>
                  )}
                </div>

                <dl className="kv">
                  <div className="kv-row">
                    <dt>Current binary SHA-256</dt>
                    <dd>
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
                    </dd>
                  </div>
                  <div className="kv-row">
                    <dt>Verified baseline SHA-256</dt>
                    <dd>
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
                    </dd>
                  </div>
                  <div className="kv-row">
                    <dt>Verified tag</dt>
                    <dd className="mono">{builds.verified_tag || '—'}</dd>
                  </div>
                </dl>

                {!builds.deployment_supported ? (
                  <InlineAlert tone="info" icon="info" title="Deployment & rollback are not supported in this build">
                    {builds.note || 'Deploying or rolling back binaries is planned for a later phase. Blueprint reports deployment as unavailable rather than offering controls it cannot honour.'}
                  </InlineAlert>
                ) : (
                  <InlineAlert tone="info" compact icon="info">
                    {builds.note || 'The server reports deployment support. Deployment workflows are still managed outside Blueprint in this phase.'}
                  </InlineAlert>
                )}

                <div>
                  <span className="mini-label">Available binaries ({builds.available_binaries.length})</span>
                  {builds.available_binaries.length === 0 ? (
                    <p className="muted-text small">No candidate binaries are listed.</p>
                  ) : (
                    <div className="table-wrap">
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
              </div>
            ) : null}
          </Card>
        </div>

        <div className="stack">
          <Card eyebrow="Safeguards" title="How service control works">
            <ul className="note-list">
              <li>Only services with IDs <code className="mono">game_gateway</code> and <code className="mono">recorder_gateway</code> expose lifecycle controls.</li>
              <li>Blueprint refuses to touch processes it does not own or ports that belong to unrelated programs.</li>
              <li>Each action requires an owner/admin session, Developer Mode and a typed confirmation token (<code className="mono">START</code>, <code className="mono">STOP</code> or <code className="mono">RESTART</code>).</li>
              <li>Stopping the game gateway disconnects online players; offline-only save operations (Developer Mode edits, Archive clone and restore) require both the game gateway and recorder gateway to be stopped.</li>
              <li>Every control action is written to the audit log with the acting administrator and the target service.</li>
            </ul>
          </Card>

          <Card eyebrow="Player impact" title="Gateway state">
            <p className="muted-text">
              When either the game gateway or the recorder gateway is running, direct save edits and Archive restores are refused by the server. Stop both gateways
              here first, perform the operation, then start them again. Online player counts on the Overview come from the game gateway session registry.
            </p>
            <a className="btn btn-sm card-link" href="#/archive">
              Open Archive <Icon name="arrowRight" size={14} />
            </a>
          </Card>
        </div>
      </div>

      {dialog ? (
        <ServiceActionDialog
          svc={dialog.svc}
          action={dialog.action}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            servicesState.reload(true);
            buildsState.reload(true);
          }}
        />
      ) : null}
    </>
  );
}

function ServiceActionDialog({
  svc,
  action,
  onClose,
  onDone,
}: {
  svc: ServiceStatus;
  action: ServiceAction;
  onClose: () => void;
  onDone: () => void;
}) {
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const confirmWord = action.toUpperCase();
  const verb = action === 'start' ? 'Start' : action === 'stop' ? 'Stop' : 'Restart';

  const effect =
    action === 'start'
      ? `${svc.label} will be started and begin accepting connections${svc.port !== null ? ` on port ${svc.port}` : ''}.`
      : action === 'stop'
        ? `${svc.label} will be stopped. Connected players are disconnected and new connections fail until the service is started again.`
        : `${svc.label} will be stopped and started again. Connected players are briefly disconnected while it restarts.`;

  const submit = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await api<unknown>(`/api/services/${encodeURIComponent(svc.id)}/${action}`, { method: 'POST', body: { confirm: confirmWord } });
      toast.push(`${svc.label} (${svc.id}) ${action === 'stop' ? 'was stopped' : action === 'start' ? 'was started' : 'is restarting'}. The action was logged to the audit trail.`, 'ok', `${verb} requested`);
      onDone();
    } catch (err) {
      setError(toApiError(err).message);
      setBusy(false);
    }
  };

  return (
    <ConfirmDialog
      open
      eyebrow="Services & Builds · supervised action"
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
        </dl>
        <p className="fine-print">
          Blueprint only touches processes started from this repository. If the port or PID belongs to another program the server refuses the action and reports why.
        </p>
      </div>
    </ConfirmDialog>
  );
}

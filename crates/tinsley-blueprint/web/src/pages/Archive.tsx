import { useState } from 'react';
import { api, toApiError } from '../api';
import { useAccounts, useAsync } from '../hooks';
import { normalizeCheckpointDetail, normalizeCheckpoints, normalizeCloneResult, normalizeRestoreResult, normalizeServices, normalizeVerify } from '../normalize';
import { deriveGateway, gatewayBlockReason } from '../dev';
import type { GatewayState } from '../dev';
import type { CheckpointDetail, CheckpointSummary, ServiceStatus, VerifyResult } from '../types';
import { isAdminRole, isStaffRole, useCapability, useSession } from '../session';
import { cx, fmtBytes, fmtDateTime, fmtNumber, fmtRelative, text, titleCase } from '../format';
import { Icon } from '../components/Icons';
import { AccountPicker } from '../components/AccountPicker';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { Modal } from '../components/Modal';
import { DataValue } from '../components/DataValue';
import { useToast } from '../components/Toast';
import {
  AccessNotice,
  CapabilityNotice,
  Card,
  CopyButton,
  EmptyState,
  ErrorState,
  Field,
  InlineAlert,
  PageHeader,
  Pill,
  SkeletonRows,
  SubHead,
} from '../components/ui';

type ArchiveDialog = { kind: 'create' } | { kind: 'clone'; cp: CheckpointSummary } | { kind: 'restore'; cp: CheckpointSummary } | null;

export function ArchivePage() {
  const { user } = useSession();
  if (!isStaffRole(user.role)) {
    return (
      <>
        <PageHeader eyebrow="Operations" title="Archive" description="Immutable checkpoints of tester state, with integrity verification and guarded clone/restore." />
        <AccessNotice required="owner, admin or game master">
          Reading checkpoints requires an owner, admin or game master role. Cloning, restoring and creating snapshots require an owner or admin.
        </AccessNotice>
      </>
    );
  }
  return <ArchiveView />;
}

function ArchiveView() {
  const { user } = useSession();
  const toast = useToast();
  const { feature: archiveFeature, blocked: archiveBlocked } = useCapability('archive_checkpoints');
  const canMutate = isAdminRole(user.role) && !archiveBlocked;

  const listState = useAsync<CheckpointSummary[]>(
    (signal) => (archiveBlocked ? Promise.resolve([]) : api<unknown>('/api/archive/checkpoints', { signal }).then(normalizeCheckpoints)),
    [archiveBlocked],
  );
  const servicesState = useAsync<ServiceStatus[]>((signal) => api<unknown>('/api/services', { signal }).then(normalizeServices), []);

  const checkpoints = listState.data ?? [];
  const gateway = deriveGateway(servicesState.data);
  const gatewayRunning = gateway.known && gateway.running;
  const gatewayUnknown = servicesState.error !== null || (servicesState.data !== null && servicesState.data.length > 0 && !gateway.known);

  const [selectedName, setSelectedName] = useState<string | null>(null);
  const [dialog, setDialog] = useState<ArchiveDialog>(null);
  const [verifyResults, setVerifyResults] = useState<Record<string, VerifyResult>>({});
  const [verifying, setVerifying] = useState<string | null>(null);

  const detailState = useAsync<CheckpointDetail | null>(
    (signal) => {
      if (!selectedName) return Promise.resolve(null);
      return api<unknown>(`/api/archive/checkpoints/${encodeURIComponent(selectedName)}`, { signal }).then(normalizeCheckpointDetail);
    },
    [selectedName],
  );
  const detail = selectedName ? detailState.data : null;

  const refreshAll = (selectName?: string) => {
    listState.reload(true);
    servicesState.reload(true);
    if (selectName) {
      if (selectName === selectedName) detailState.reload(true);
      else setSelectedName(selectName);
    } else if (selectedName) {
      detailState.reload(true);
    }
  };

  const verify = async (name: string) => {
    if (verifying) return;
    setVerifying(name);
    try {
      const res = normalizeVerify(await api<unknown>(`/api/archive/checkpoints/${encodeURIComponent(name)}/verify`, { method: 'POST', body: {} }));
      setVerifyResults((prev) => ({ ...prev, [name]: res }));
      toast.push(
        res.ok ? `Every file in “${name}” matches its recorded SHA-256.` : `${res.mismatches.length} mismatch${res.mismatches.length === 1 ? '' : 'es'} reported for “${name}”.`,
        res.ok ? 'ok' : 'danger',
        res.ok ? 'Integrity verified' : 'Integrity mismatch detected',
      );
    } catch (err) {
      toast.push(toApiError(err).message, 'danger', 'Verification failed');
    } finally {
      setVerifying(null);
    }
  };

  const clearResults = () => {
    setVerifyResults({});
    toast.push('Verification results cleared.', 'info');
  };

  const selectedResult = selectedName ? verifyResults[selectedName] ?? null : null;
  const anyResults = Object.keys(verifyResults).length > 0;

  return (
    <>
      <PageHeader
        eyebrow="Operations"
        title="Archive"
        description="Immutable checkpoints of tester state. Inspect manifests, verify file hashes, create fresh snapshots, and clone or restore only when both the game gateway and recorder gateway are stopped."
        meta={
          <>
            {listState.data ? <span className="meta-stamp">{fmtNumber(checkpoints.length, true)} checkpoint{checkpoints.length === 1 ? '' : 's'}</span> : null}
            <GatePill gateway={gateway} gatewayUnknown={gatewayUnknown} />
          </>
        }
        actions={
          <>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => refreshAll()}
              disabled={listState.loading || archiveBlocked}
            >
              <Icon name="refresh" size={15} />
              {listState.loading && listState.data ? 'Refreshing…' : 'Refresh'}
            </button>
            <button
              type="button"
              className="btn btn-sm btn-primary"
              onClick={() => setDialog({ kind: 'create' })}
              disabled={!canMutate}
              title={archiveBlocked ? 'Archive checkpoints capability is unavailable.' : canMutate ? 'Create a new snapshot of an account' : 'Creating snapshots requires an owner or admin role.'}
            >
              <Icon name="plus" size={15} />
              New snapshot
            </button>
          </>
        }
      />

      <CapabilityNotice id="archive_checkpoints" />

      {archiveBlocked ? (
        <InlineAlert tone="warn" icon="ban" compact title="Archive checkpoints are unavailable in this build">
          {archiveFeature?.note || 'The backend reports archive_checkpoints as unavailable. Checkpoint listing, verification and restore are disabled.'}
        </InlineAlert>
      ) : null}

      {archiveBlocked ? null : listState.error && !listState.data ? (
        <ErrorState error={listState.error} onRetry={() => listState.reload(false)} title="Could not load checkpoints" />
      ) : listState.loading && !listState.data ? (
        <div className="card">
          <SkeletonRows rows={6} />
        </div>
      ) : checkpoints.length === 0 ? (
        <div className="card">
          <EmptyState
            icon="archive"
            title="No checkpoints recorded"
            hint="Checkpoints live under the data checkpoints directory. Create a snapshot to capture an account's current saves."
            action={
              canMutate ? (
                <button type="button" className="btn btn-primary btn-sm" onClick={() => setDialog({ kind: 'create' })}>
                  <Icon name="plus" size={15} />
                  New snapshot
                </button>
              ) : undefined
            }
          />
        </div>
      ) : (
        <>
          {listState.error ? (
            <InlineAlert tone="warn" compact>
              Refresh failed — showing the last successful list: {listState.error.message}
            </InlineAlert>
          ) : null}
          <div className="grid grid-archive">
            <div className="stack">
              {checkpoints.map((cp) => {
                const isSelected = cp.name === selectedName;
                const result = verifyResults[cp.name];
                const blockedReason = archiveBlocked
                  ? `${archiveFeature?.label || 'Archive checkpoints'}: ${archiveFeature?.note || 'unavailable in this build'}.`
                  : cp.protected
                    ? 'Protected baseline checkpoints cannot be cloned or restored over.'
                    : !canMutate
                      ? 'Cloning and restoring require an owner or admin role.'
                      : undefined;
                return (
                  <article className={cx('cp-card', isSelected && 'is-selected', cp.protected && 'is-protected')} key={cp.name}>
                    <div className="cp-head">
                      <div className="cp-title-wrap">
                        <h3 className="cp-name mono break-all">{cp.name}</h3>
                        <div className="pill-row">
                          {cp.protected ? (
                            <Pill tone="gold" icon="lock">
                              Protected baseline
                            </Pill>
                          ) : (
                            <Pill tone="muted">{cp.kind ? titleCase(cp.kind) : 'Checkpoint'}</Pill>
                          )}
                          {cp.protected && cp.kind ? <Pill tone="muted">{titleCase(cp.kind)}</Pill> : null}
                          {result ? (
                            result.ok ? (
                              <Pill tone="ok" icon="check">
                                Verified
                              </Pill>
                            ) : (
                              <Pill tone="danger" icon="alertTriangle">
                                Mismatch
                              </Pill>
                            )
                          ) : null}
                        </div>
                      </div>
                    </div>

                    <dl className="cp-meta">
                      <div>
                        <dt>Files</dt>
                        <dd className="mono">{fmtNumber(cp.files, true)}</dd>
                      </div>
                      <div>
                        <dt>Size</dt>
                        <dd className="mono">{fmtBytes(cp.size_bytes)}</dd>
                      </div>
                      <div>
                        <dt>Created</dt>
                        <dd title={cp.created_ms ? fmtDateTime(cp.created_ms) : undefined}>{cp.created_ms ? fmtDateTime(cp.created_ms) : '—'}</dd>
                      </div>
                      <div>
                        <dt>Task / step</dt>
                        <dd className="mono">
                          {cp.task_id !== null ? `T${text(cp.task_id)}${cp.step_idx !== null ? ` / S${text(cp.step_idx)}` : ''}` : '—'}
                        </dd>
                      </div>
                    </dl>

                    {cp.protected ? (
                      <p className="cp-protected-note">
                        <Icon name="lock" size={14} /> Protected checkpoints can be inspected and verified, but Blueprint never clones, restores over or deletes them.
                      </p>
                    ) : null}

                    <div className="cp-actions">
                      <button type="button" className={cx('btn btn-sm', isSelected && 'btn-active')} onClick={() => setSelectedName(cp.name)} aria-pressed={isSelected}>
                        <Icon name="eye" size={14} />
                        Inspect
                      </button>
                      <button type="button" className="btn btn-sm" onClick={() => void verify(cp.name)} disabled={verifying !== null}>
                        {verifying === cp.name ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="check" size={14} />}
                        Verify
                      </button>
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => setDialog({ kind: 'clone', cp })}
                        disabled={Boolean(blockedReason)}
                        title={blockedReason ?? 'Clone this checkpoint into a disposable account (both gateways must be stopped)'}
                      >
                        <Icon name="copy" size={14} />
                        Clone…
                      </button>
                      <button
                        type="button"
                        className="btn btn-sm btn-danger-ghost"
                        onClick={() => setDialog({ kind: 'restore', cp })}
                        disabled={Boolean(blockedReason)}
                        title={blockedReason ?? 'Restore an account from this checkpoint (both gateways must be stopped)'}
                      >
                        <Icon name="restart" size={14} />
                        Restore…
                      </button>
                    </div>
                  </article>
                );
              })}
            </div>

            <div className="stack">
              <div className="sticky-wrap">
                {!selectedName ? (
                  <Card eyebrow="Inspector" title="Checkpoint detail">
                    <EmptyState compact icon="archive" title="Select a checkpoint" hint="Choose Inspect on a checkpoint to read its manifest, list files with SHA-256 hashes and verify integrity." />
                  </Card>
                ) : detailState.loading && !detail ? (
                  <div className="card">
                    <SkeletonRows rows={6} />
                  </div>
                ) : detailState.error && !detail ? (
                  <ErrorState error={detailState.error} onRetry={() => detailState.reload(false)} title={`Could not inspect “${selectedName}”`} />
                ) : detail ? (
                  <Card
                    eyebrow="Inspector"
                    title={<span className="mono cp-detail-title">{detail.name || selectedName}</span>}
                    actions={
                      <>
                        <button type="button" className="btn btn-sm" onClick={() => void verify(detail.name || selectedName)} disabled={verifying !== null}>
                          {verifying === (detail.name || selectedName) ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="check" size={14} />}
                          Verify integrity
                        </button>
                        {anyResults ? (
                          <button type="button" className="btn btn-sm btn-ghost" onClick={clearResults}>
                            Clear results
                          </button>
                        ) : null}
                      </>
                    }
                  >
                    <div className="stack-sm">
                      <div className="pill-row">
                        {detail.protected ? (
                          <Pill tone="gold" icon="lock">
                            Protected baseline
                          </Pill>
                        ) : (
                          <Pill tone="muted">Unprotected</Pill>
                        )}
                        <Pill tone="muted" mono>
                          {fmtNumber(detail.files.length, true)} files
                        </Pill>
                      </div>

                      {selectedResult ? (
                        selectedResult.ok ? (
                          <InlineAlert tone="ok" icon="check" title="Integrity verified" actions={<button type="button" className="btn btn-sm btn-ghost" onClick={clearResults}>Clear result</button>}>
                            Every file matches the SHA-256 hash recorded in the checkpoint manifest.
                          </InlineAlert>
                        ) : (
                          <div className="stack-sm">
                            <InlineAlert
                              tone="danger"
                              icon="alertTriangle"
                              title={`Integrity mismatch — ${selectedResult.mismatches.length} entr${selectedResult.mismatches.length === 1 ? 'y' : 'ies'} differ`}
                              actions={<button type="button" className="btn btn-sm btn-ghost" onClick={clearResults}>Clear result</button>}
                            >
                              Files in this checkpoint no longer match its manifest. Do not restore or clone from it until the differences are understood.
                            </InlineAlert>
                            <div className="table-wrap">
                              <div className="panel-inset">
                                <DataValue value={selectedResult.mismatches} empty="No mismatch detail was returned." />
                              </div>
                            </div>
                          </div>
                        )
                      ) : (
                        <p className="fine-print">
                          <Icon name="info" size={13} /> No verification result for this checkpoint yet. Verify integrity hashes every file against the manifest.
                        </p>
                      )}

                      <div>
                        <SubHead title={`Files (${detail.files.length})`} hint="Recorded sizes and SHA-256 digests from the checkpoint manifest." />
                        {detail.files.length === 0 ? (
                          <p className="muted-text">This checkpoint reports no files.</p>
                        ) : (
                          <div className="table-wrap cp-files">
                            <table className="table table-compact">
                              <thead>
                                <tr>
                                  <th scope="col">File</th>
                                  <th scope="col" className="num">Size</th>
                                  <th scope="col">SHA-256</th>
                                </tr>
                              </thead>
                              <tbody>
                                {detail.files.map((f, i) => (
                                  <tr key={`${f.name}-${i}`}>
                                    <td className="mono break-all">{f.name}</td>
                                    <td className="num mono nowrap">{fmtBytes(f.size_bytes)}</td>
                                    <td>
                                      {f.sha256 ? (
                                        <span className="hash-cell">
                                          <span className="mono hash-text" title={f.sha256}>
                                            {f.sha256.length > 20 ? `${f.sha256.slice(0, 20)}…` : f.sha256}
                                          </span>
                                          <CopyButton value={f.sha256} label={`SHA-256 of ${f.name}`} />
                                        </span>
                                      ) : (
                                        <span className="dv-empty">—</span>
                                      )}
                                    </td>
                                  </tr>
                                ))}
                              </tbody>
                            </table>
                          </div>
                        )}
                      </div>

                      <details className="disclosure">
                        <summary>
                          <Icon name="file" size={14} />
                          Manifest JSON
                        </summary>
                        <div className="manifest-wrap">
                          <div className="manifest-bar">
                            <span className="eyebrow">checkpoint manifest</span>
                            <CopyButton value={safeJson(detail.manifest)} label="manifest JSON" />
                          </div>
                          <pre className="json-block" tabIndex={0} aria-label="Checkpoint manifest JSON">
                            {safeJson(detail.manifest)}
                          </pre>
                        </div>
                      </details>
                    </div>
                  </Card>
                ) : null}
              </div>
            </div>
          </div>
        </>
      )}

      {dialog?.kind === 'create' ? (
        <CreateSnapshotDialog
          onClose={() => setDialog(null)}
          onDone={(name) => {
            setDialog(null);
            refreshAll(name);
          }}
        />
      ) : null}

      {dialog?.kind === 'clone' ? (
        <CloneDialog
          cp={dialog.cp}
          gateway={gateway}
          gatewayRunning={gatewayRunning}
          gatewayUnknown={gatewayUnknown}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            refreshAll();
          }}
        />
      ) : null}

      {dialog?.kind === 'restore' ? (
        <RestoreDialog
          cp={dialog.cp}
          gateway={gateway}
          gatewayRunning={gatewayRunning}
          gatewayUnknown={gatewayUnknown}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            refreshAll();
          }}
        />
      ) : null}
    </>
  );
}

function safeJson(value: unknown): string {
  try {
    return JSON.stringify(value, null, 2) ?? 'null';
  } catch {
    return String(value);
  }
}

function GatePill({ gateway, gatewayUnknown }: { gateway: GatewayState; gatewayUnknown: boolean }) {
  if (gateway.known) {
    return (
      <Pill tone={gateway.running ? 'warn' : 'ok'} dot icon="server">
        {gateway.running
          ? `${gateway.label}: running${gateway.port ? ` :${gateway.port}` : ''}`
          : 'Game + recorder gateways: stopped'}
      </Pill>
    );
  }
  return (
    <Pill tone={gatewayUnknown ? 'warn' : 'muted'} dot icon="server">
      Gateway status {gatewayUnknown ? 'unknown' : 'not reported'}
    </Pill>
  );
}

/* ================================================================== */
/* Dialogs                                                             */
/* ================================================================== */

function CreateSnapshotDialog({ onClose, onDone }: { onClose: () => void; onDone: (name: string) => void }) {
  const toast = useToast();
  const { accounts, loading: accountsLoading, error: accountsError, reload: reloadAccounts } = useAccounts();
  const [name, setName] = useState('');
  const [selected, setSelected] = useState<string[]>([]);
  const [kind, setKind] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const nameValid = /^[A-Za-z0-9][A-Za-z0-9._-]{1,63}$/.test(name.trim());
  const account = selected[0] ?? '';
  const issue = !nameValid
    ? 'Snapshot name must be 2–64 characters: letters, digits, dots, underscores or hyphens, starting with a letter or digit.'
    : !account
      ? 'Choose the account to snapshot.'
      : null;

  const submit = async () => {
    if (busy || issue) return;
    setBusy(true);
    setError(null);
    try {
      await api<unknown>('/api/archive/checkpoints', {
        method: 'POST',
        body: { name: name.trim(), account, kind: kind.trim() || undefined },
      });
      toast.push(`Snapshot “${name.trim()}” of ${account} was requested. It now appears in the checkpoint list.`, 'ok', 'Snapshot created');
      onDone(name.trim());
    } catch (err) {
      setError(toApiError(err).message);
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      onClose={() => {
        if (!busy) onClose();
      }}
      dismissible={!busy}
      eyebrow="Archive"
      title="Create checkpoint snapshot"
      size="md"
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button type="button" className="btn btn-primary" onClick={() => void submit()} disabled={busy || Boolean(issue)} title={issue ?? 'Create snapshot'}>
            {busy ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="archive" size={15} />}
            {busy ? 'Creating…' : 'Create snapshot'}
          </button>
        </>
      }
    >
      <div className="form-stack">
        <InlineAlert tone="info" compact icon="info">
          Blueprint writes the snapshot under <code className="mono">data/checkpoints/&lt;name&gt;/</code> with a manifest and <code className="mono">SHA256SUMS</code>. Existing checkpoints are
          never overwritten.
        </InlineAlert>

        <Field
          label="Snapshot name"
          htmlFor="cp-name"
          required
          hint="Used as the directory name and checkpoint identifier. Choose something descriptive and unique."
          error={name && !nameValid ? 'Invalid name — use 2–64 letters, digits, dots, underscores or hyphens.' : undefined}
        >
          <input id="cp-name" className="input mono" data-autofocus type="text" value={name} onChange={(e) => setName(e.target.value)} placeholder="e.g. pre_event_20261227" autoComplete="off" spellCheck={false} maxLength={64} />
        </Field>

        <div>
          <div className="field-label">
            Account <span className="field-req" aria-hidden="true">*</span>
          </div>
          <AccountPicker
            accounts={accounts}
            loading={accountsLoading}
            error={accountsError}
            onRetry={reloadAccounts}
            selected={selected}
            onChange={setSelected}
            multiple={false}
            placeholder="Search for the account to snapshot…"
            ariaLabel="Choose the account to snapshot"
          />
        </div>

        <Field label="Kind (optional)" htmlFor="cp-kind" hint="Free-form label recorded in the manifest, e.g. manual or pre_event.">
          <input id="cp-kind" className="input mono" type="text" value={kind} onChange={(e) => setKind(e.target.value)} placeholder="manual" autoComplete="off" spellCheck={false} maxLength={32} />
        </Field>

        {error ? (
          <InlineAlert tone="danger" compact title="Snapshot failed">
            {error}
          </InlineAlert>
        ) : null}
      </div>
    </Modal>
  );
}

function CloneDialog({
  cp,
  gateway,
  gatewayRunning,
  gatewayUnknown,
  onClose,
  onDone,
}: {
  cp: CheckpointSummary;
  gateway: GatewayState;
  gatewayRunning: boolean;
  gatewayUnknown: boolean;
  onClose: () => void;
  onDone: () => void;
}) {
  const toast = useToast();
  const { accounts, loading: accountsLoading, error: accountsError, reload: reloadAccounts } = useAccounts();
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const target = (selected[0] ?? '').trim();

  const validateTarget = (value: string): string | null => {
    if (!/^[A-Za-z0-9_-]+$/.test(value)) return 'Use only letters, digits, underscores or hyphens (max 96 characters).';
    if (value.length > 96) return 'Target account must be at most 96 characters.';
    if (!/^(qa_|cp_|auto_)/.test(value)) return 'Disposable target required: name must start with qa_, cp_ or auto_.';
    return null;
  };
  const targetIssue = !target ? 'Enter a disposable target account (qa_, cp_ or auto_ prefix).' : validateTarget(target);
  const gatewayNote = gatewayBlockReason(gateway);

  const submit = async () => {
    if (busy || targetIssue || gatewayNote) return;
    setBusy(true);
    setError(null);
    try {
      const res = normalizeCloneResult(
        await api<unknown>('/api/archive/clone', { method: 'POST', body: { checkpoint: cp.name, target_account: target, confirm: 'CLONE' } }),
      );
      toast.push(
        `“${cp.name}” was cloned into ${res.target_account || target} (${fmtNumber(res.files_cloned, true)} file${res.files_cloned === 1 ? '' : 's'}).${
          res.pre_checkpoint ? ` Pre-clone checkpoint: ${res.pre_checkpoint}.` : ''
        }`,
        'ok',
        'Clone complete',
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
      eyebrow="Archive · clone"
      title={`Clone “${cp.name}”?`}
      tone="danger"
      confirmWord="CLONE"
      confirmLabel="Clone checkpoint"
      busy={busy}
      error={error}
      disabled={Boolean(gatewayNote) || Boolean(targetIssue)}
      disabledNote={gatewayNote ?? targetIssue ?? undefined}
      onCancel={() => {
        if (!busy) onClose();
      }}
      onConfirm={() => void submit()}
      size="md"
    >
      <div className="stack-sm">
        <InlineAlert tone="danger" compact icon="alertTriangle" title="Overwrites the target account's save files">
          Cloning replaces the target account&apos;s live saves with the contents of this checkpoint. The target must be a <strong>disposable account</strong>
          {' '}whose name starts with <code className="mono">qa_</code>, <code className="mono">cp_</code> or <code className="mono">auto_</code>. Real player accounts are refused by
          the server.
        </InlineAlert>

        <dl className="kv kv-compact">
          <div className="kv-row">
            <dt>Source checkpoint</dt>
            <dd className="mono break-all">{cp.name}</dd>
          </div>
          <div className="kv-row">
            <dt>Files / size</dt>
            <dd>
              {fmtNumber(cp.files, true)} files · {fmtBytes(cp.size_bytes)}
            </dd>
          </div>
          <div className="kv-row">
            <dt>Gateways</dt>
            <dd>
              {gateway.known ? (
                <Pill tone={gateway.running ? 'warn' : 'ok'} dot>
                  {gateway.running
                    ? `${gateway.label} running${gateway.port ? ` on port ${gateway.port}` : ''}`
                    : 'Game gateway and recorder gateway stopped'}
                </Pill>
              ) : (
                <Pill tone="warn" dot>
                  Unknown
                </Pill>
              )}
            </dd>
          </div>
        </dl>

        {gatewayUnknown && !gatewayRunning ? (
          <InlineAlert tone="info" compact>
            Gateway status could not be confirmed from the service list. The server still refuses the clone while either the game gateway or recorder gateway is running.
          </InlineAlert>
        ) : null}

        <div>
          <div className="field-label">
            Disposable target account <span className="field-req" aria-hidden="true">*</span>
          </div>
          <AccountPicker
            accounts={accounts}
            loading={accountsLoading}
            error={accountsError}
            onRetry={reloadAccounts}
            selected={selected}
            onChange={setSelected}
            multiple={false}
            allowCustom
            validateCustom={validateTarget}
            placeholder="Pick an existing disposable account or type a new qa_/cp_/auto_ name…"
            ariaLabel="Choose or type the disposable target account"
          />
          {target && targetIssue ? <div className="field-error">{targetIssue}</div> : null}
          <p className="field-hint">Only accounts prefixed qa_, cp_ or auto_ are accepted. Existing accounts appear in the list; new disposable names can be typed.</p>
        </div>
      </div>
    </ConfirmDialog>
  );
}

function RestoreDialog({
  cp,
  gateway,
  gatewayRunning,
  gatewayUnknown,
  onClose,
  onDone,
}: {
  cp: CheckpointSummary;
  gateway: GatewayState;
  gatewayRunning: boolean;
  gatewayUnknown: boolean;
  onClose: () => void;
  onDone: () => void;
}) {
  const toast = useToast();
  const { accounts, loading: accountsLoading, error: accountsError, reload: reloadAccounts } = useAccounts();
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const account = (selected[0] ?? '').trim();
  const issue = !account ? 'Choose the account to restore.' : null;
  const gatewayNote = gatewayBlockReason(gateway);

  const submit = async () => {
    if (busy || issue || gatewayNote) return;
    setBusy(true);
    setError(null);
    try {
      const res = normalizeRestoreResult(
        await api<unknown>('/api/archive/restore', { method: 'POST', body: { checkpoint: cp.name, account, confirm: 'RESTORE' } }),
      );
      toast.push(
        `${res.account || account} was restored from “${cp.name}” (${fmtNumber(res.restored_files, true)} file${res.restored_files === 1 ? '' : 's'}).${
          res.pre_restore_checkpoint ? ` Pre-restore checkpoint: ${res.pre_restore_checkpoint}.` : ' No pre-restore checkpoint was needed.'
        }`,
        'ok',
        'Restore complete',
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
      eyebrow="Archive · restore"
      title={`Restore “${cp.name}” into a live account?`}
      tone="danger"
      confirmWord="RESTORE"
      confirmLabel="Restore checkpoint"
      busy={busy}
      error={error}
      disabled={Boolean(gatewayNote) || Boolean(issue)}
      disabledNote={gatewayNote ?? issue ?? undefined}
      onCancel={() => {
        if (!busy) onClose();
      }}
      onConfirm={() => void submit()}
      size="md"
    >
      <div className="stack-sm">
        <InlineAlert tone="danger" compact icon="alertTriangle" title="Overwrites the account's current save state">
          Restoring replaces this account&apos;s live saves with the checkpoint contents. Blueprint creates an automatic <strong>pre-restore checkpoint</strong> first and
          records an audit entry, but anything written after the checkpoint is lost from the live account.
        </InlineAlert>

        <dl className="kv kv-compact">
          <div className="kv-row">
            <dt>Checkpoint</dt>
            <dd className="mono break-all">{cp.name}</dd>
          </div>
          <div className="kv-row">
            <dt>Files / size</dt>
            <dd>
              {fmtNumber(cp.files, true)} files · {fmtBytes(cp.size_bytes)}
            </dd>
          </div>
          <div className="kv-row">
            <dt>Created</dt>
            <dd>{cp.created_ms ? `${fmtDateTime(cp.created_ms)} (${fmtRelative(cp.created_ms)})` : '—'}</dd>
          </div>
          <div className="kv-row">
            <dt>Gateways</dt>
            <dd>
              {gateway.known ? (
                <Pill tone={gateway.running ? 'warn' : 'ok'} dot>
                  {gateway.running
                    ? `${gateway.label} running${gateway.port ? ` on port ${gateway.port}` : ''}`
                    : 'Game gateway and recorder gateway stopped'}
                </Pill>
              ) : (
                <Pill tone="warn" dot>
                  Unknown
                </Pill>
              )}
            </dd>
          </div>
        </dl>

        {gatewayUnknown && !gatewayRunning ? (
          <InlineAlert tone="info" compact>
            Gateway status could not be confirmed from the service list. The server still refuses the restore while either the game gateway or recorder gateway is running.
          </InlineAlert>
        ) : null}

        <div>
          <div className="field-label">
            Account to restore <span className="field-req" aria-hidden="true">*</span>
          </div>
          <AccountPicker
            accounts={accounts}
            loading={accountsLoading}
            error={accountsError}
            onRetry={reloadAccounts}
            selected={selected}
            onChange={setSelected}
            multiple={false}
            placeholder="Search for the account to overwrite…"
            ariaLabel="Choose the account to restore"
          />
        </div>
      </div>
    </ConfirmDialog>
  );
}

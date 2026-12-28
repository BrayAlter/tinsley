import { useEffect, useMemo, useState } from 'react';
import { api, toApiError } from '../api';
import { useAccounts, useAsync, useDebounced } from '../hooks';
import { normalizeCheckpointDetail, normalizeCheckpoints, normalizeCloneResult, normalizeRestoreResult, normalizeServices, normalizeVerify, rec } from '../normalize';
import { deriveGateway, gatewayBlockReason } from '../dev';
import type { GatewayState } from '../dev';
import type { CheckpointDetail, CheckpointFile, CheckpointSummary, ServiceStatus, VerifyResult } from '../types';
import { isAdminRole, isStaffRole, useCapability, useDatabaseMode, useSession } from '../session';
import { cx, fmtBytes, fmtRelative, text, titleCase, toNum } from '../format';
import { Icon } from '../components/Icons';
import { AccountPicker } from '../components/AccountPicker';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { Modal } from '../components/Modal';
import { DataValue } from '../components/DataValue';
import { useToast } from '../components/Toast';
import {
  AccessNotice,
  CapabilityNotice,
  CopyButton,
  EmptyState,
  ErrorState,
  Field,
  InlineAlert,
  PageHeader,
  Pill,
  SkeletonRows,
} from '../components/ui';

/** Backend archive additions may expose these flags; absent fields stay falsy. */
interface CheckpointSummaryExt extends CheckpointSummary {
  source_immutable?: boolean;
}

interface CheckpointDetailExt extends CheckpointDetail {
  source_immutable?: boolean;
}

interface VerifyOutcome {
  result: VerifyResult;
  at: number;
}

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

type ArchiveDialog = { kind: 'create' } | { kind: 'clone'; cp: CheckpointSummaryExt } | { kind: 'restore'; cp: CheckpointSummaryExt } | null;
type ListFilter = 'all' | 'protected' | 'standard';

interface MismatchRow {
  name: string;
  reason: string;
  expected: string;
  actual: string;
}

interface CompareRow {
  name: string;
  status: 'changed' | 'added' | 'removed';
  mine: CheckpointFile | undefined;
  other: CheckpointFile | undefined;
}

function isImmutableSource(cp: { protected: boolean; source_immutable?: boolean }): boolean {
  return cp.protected || Boolean(cp.source_immutable);
}

function withSourceImmutableFlags(summaries: CheckpointSummary[], raw: unknown): CheckpointSummaryExt[] {
  const list = Array.isArray(raw) ? raw : rec(raw).checkpoints;
  const flags = new Map<string, boolean>();
  if (Array.isArray(list)) {
    for (const item of list) {
      const r = rec(item);
      const name = typeof r.name === 'string' ? r.name : '';
      if (name) flags.set(name, Boolean(r.source_immutable));
    }
  }
  return summaries.map((c) => ({ ...c, source_immutable: flags.get(c.name) ?? c.protected }));
}

function withDetailSourceImmutable(raw: unknown): CheckpointDetailExt {
  const detail = normalizeCheckpointDetail(raw);
  return { ...detail, source_immutable: Boolean(rec(raw).source_immutable) || detail.protected };
}

function safeJson(value: unknown): string {
  try {
    return JSON.stringify(value, null, 2) ?? 'null';
  } catch {
    return String(value);
  }
}

function parseMismatches(list: unknown[]): MismatchRow[] | null {
  if (list.length === 0) return null;
  const rows: MismatchRow[] = [];
  for (const item of list) {
    if (!item || typeof item !== 'object' || Array.isArray(item)) return null;
    const r = item as Record<string, unknown>;
    const name = text(r.name ?? r.file ?? r.path);
    if (!name) return null;
    rows.push({
      name,
      reason: text(r.reason ?? r.detail ?? r.kind ?? r.error ?? ''),
      expected: text(r.expected_sha256 ?? r.expected ?? ''),
      actual: text(r.actual_sha256 ?? r.actual ?? ''),
    });
  }
  return rows;
}

export function ArchivePage() {
  const { user } = useSession();
  if (!isStaffRole(user.role)) {
    return (
      <div className="arc-page">
        <PageHeader
          eyebrow={undefined}
          title="Archive"
          description="Immutable checkpoints of tester state, with integrity verification and guarded clone/restore."
        />
        <AccessNotice required="owner, admin or game master">
          Reading checkpoints requires an owner, admin or game master role. Cloning, restoring and creating snapshots require an owner or admin.
        </AccessNotice>
      </div>
    );
  }
  return <ArchiveView />;
}

function ArchiveView() {
  const { user } = useSession();
  const toast = useToast();
  const { feature: archiveFeature, blocked: archiveBlocked } = useCapability('archive_checkpoints');
  const dbMode = useDatabaseMode();
  const canMutate = isAdminRole(user.role) && !archiveBlocked && !dbMode;

  const listState = useAsync<CheckpointSummaryExt[]>(
    (signal) =>
      archiveBlocked
        ? Promise.resolve([])
        : api<unknown>('/api/archive/checkpoints', { signal }).then((raw) => withSourceImmutableFlags(normalizeCheckpoints(raw), raw)),
    [archiveBlocked],
  );
  const servicesState = useAsync<ServiceStatus[]>((signal) => api<unknown>('/api/services', { signal }).then(normalizeServices), []);

  const checkpoints = listState.data ?? [];
  const gateway = deriveGateway(servicesState.data);
  const gatewayRunning = gateway.known && gateway.running;
  const gatewayUnknown = servicesState.error !== null || (servicesState.data !== null && servicesState.data.length > 0 && !gateway.known);

  const [selectedName, setSelectedName] = useState<string | null>(null);
  const [dialog, setDialog] = useState<ArchiveDialog>(null);
  const [verifyResults, setVerifyResults] = useState<Record<string, VerifyOutcome>>({});
  const [verifying, setVerifying] = useState<string | null>(null);
  const [queryInput, setQueryInput] = useState('');
  const debouncedQuery = useDebounced(queryInput.trim(), 180);
  const [filter, setFilter] = useState<ListFilter>('all');
  const [compareName, setCompareName] = useState('');
  const [compareState, setCompareState] = useState<{ loading: boolean; error: string | null; detail: CheckpointDetailExt | null }>({
    loading: false,
    error: null,
    detail: null,
  });

  useEffect(() => {
    setCompareName('');
    setCompareState({ loading: false, error: null, detail: null });
  }, [selectedName]);

  const runCompare = async () => {
    if (!selectedName || !compareName || compareName === selectedName || compareState.loading) return;
    setCompareState({ loading: true, error: null, detail: null });
    try {
      const raw = await api<unknown>(`/api/archive/checkpoints/${encodeURIComponent(compareName)}`);
      setCompareState({ loading: false, error: null, detail: withDetailSourceImmutable(raw) });
    } catch (err) {
      setCompareState({ loading: false, error: toApiError(err).message, detail: null });
    }
  };

  const detailState = useAsync<CheckpointDetailExt | null>(
    (signal) => {
      if (!selectedName) return Promise.resolve(null);
      return api<unknown>(`/api/archive/checkpoints/${encodeURIComponent(selectedName)}`, { signal }).then(withDetailSourceImmutable);
    },
    [selectedName],
  );
  const detail = selectedName ? detailState.data : null;

  const protectedCount = useMemo(() => checkpoints.filter((c) => c.protected).length, [checkpoints]);
  const totalSize = useMemo(() => checkpoints.reduce((sum, c) => sum + c.size_bytes, 0), [checkpoints]);
  const outcomes = Object.values(verifyResults);
  const verifiedOk = outcomes.filter((o) => o.result.ok).length;
  const mismatchCount = outcomes.filter((o) => !o.result.ok).length;
  const anyResults = outcomes.length > 0;

  const filtered = useMemo(() => {
    const q = debouncedQuery.toLowerCase();
    return checkpoints.filter((cp) => {
      if (filter === 'protected' && !cp.protected) return false;
      if (filter === 'standard' && cp.protected) return false;
      if (!q) return true;
      const haystack = [
        cp.name,
        cp.kind ?? '',
        cp.task_id !== null ? `t${text(cp.task_id)}` : '',
        cp.step_idx !== null ? `s${text(cp.step_idx)}` : '',
      ]
        .join(' ')
        .toLowerCase();
      return haystack.includes(q);
    });
  }, [checkpoints, filter, debouncedQuery]);

  const selectedSummary = useMemo(() => checkpoints.find((c) => c.name === selectedName) ?? null, [checkpoints, selectedName]);
  const selectedOutcome = selectedName ? verifyResults[selectedName] ?? null : null;
  const mismatchRows = selectedOutcome && !selectedOutcome.result.ok ? parseMismatches(selectedOutcome.result.mismatches) : null;

  const manifest = rec(detail?.manifest);
  const stateSummary = rec(manifest.state_summary);
  const detailHasManifest = detail?.manifest !== null && detail?.manifest !== undefined;
  const manifestAccount = typeof manifest.account === 'string' ? manifest.account : null;
  const manifestKind = typeof manifest.kind === 'string' ? manifest.kind : null;
  const manifestCreated = toNum(manifest.created_at_ms);
  const manifestSource = typeof manifest.source === 'string' ? manifest.source : null;
  const manifestVersion = toNum(manifest.snapshot_version);
  const manifestTask = toNum(stateSummary.task_id);
  const manifestStep = toNum(stateSummary.step_idx);
  const manifestMap = toNum(stateSummary.map_id);
  const manifestRole = typeof stateSummary.role_name === 'string' ? stateSummary.role_name : null;
  const manifestSynthetic = typeof manifest.synthetic === 'boolean' ? manifest.synthetic : null;
  const detailSize = (detail?.files ?? []).reduce((sum, f) => sum + f.size_bytes, 0);

  const compareRows = useMemo<CompareRow[] | null>(() => {
    const other = compareState.detail;
    if (!detail || !other) return null;
    const mine = new Map(detail.files.map((f) => [f.name, f]));
    const theirs = new Map(other.files.map((f) => [f.name, f]));
    const names = new Set([...mine.keys(), ...theirs.keys()]);
    const rows: CompareRow[] = [];
    for (const name of names) {
      const a = mine.get(name);
      const b = theirs.get(name);
      if (a && b) {
        const same = a.size_bytes === b.size_bytes && a.sha256.toLowerCase() === b.sha256.toLowerCase();
        if (!same) rows.push({ name, status: 'changed', mine: a, other: b });
      } else if (a) {
        rows.push({ name, status: 'removed', mine: a, other: undefined });
      } else if (b) {
        rows.push({ name, status: 'added', mine: undefined, other: b });
      }
    }
    const order: Record<CompareRow['status'], number> = { changed: 0, added: 1, removed: 2 };
    rows.sort((x, y) => order[x.status] - order[y.status] || x.name.localeCompare(y.name));
    return rows;
  }, [detail, compareState.detail]);
  const compareOtherName = compareState.detail?.name || compareName;
  const compareIdenticalCount =
    compareState.detail && detail ? Math.max(0, detail.files.length - (compareRows?.filter((r) => r.status !== 'added').length ?? 0)) : 0;
  const detailFilesEmpty = (detail?.files.length ?? 0) === 0;
  const detailEmptyOrZero = detail !== null && (detail.files.length === 0 || detailSize === 0);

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
      setVerifyResults((prev) => ({ ...prev, [name]: { result: res, at: Date.now() } }));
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

  const clearListFilters = () => {
    setQueryInput('');
    setFilter('all');
  };

  const cloneBlockMessage = archiveBlocked
    ? `${archiveFeature?.label || 'Archive checkpoints'}: ${archiveFeature?.note || 'unavailable in this build'}.`
    : dbMode
      ? 'Cloning local checkpoints fails closed in database mode (503 DB_MODE_UNAVAILABLE); database account snapshots are unavailable.'
    : !canMutate
      ? 'Cloning requires an owner or admin role.'
      : undefined;
  const restoreRoleMessage = archiveBlocked
    ? `${archiveFeature?.label || 'Archive checkpoints'}: ${archiveFeature?.note || 'unavailable in this build'}.`
    : dbMode
      ? 'Restoring local checkpoints fails closed in database mode (503 DB_MODE_UNAVAILABLE); database account snapshots are unavailable.'
    : !canMutate
      ? 'Restoring requires an owner or admin role.'
      : undefined;
  const inspectorCloneReason = cloneBlockMessage ?? (detailFilesEmpty ? 'Checkpoint lists no files — nothing to clone.' : undefined);
  const inspectorRestoreReason =
    restoreRoleMessage ??
    (detail?.protected
      ? 'Protected checkpoints cannot be restored over.'
      : detailFilesEmpty
        ? 'Checkpoint lists no files — nothing to restore.'
        : undefined);

  const serviceList = servicesState.data ?? [];
  const gameGateway = serviceList.find((s) => s.id === 'game_gateway') ?? null;
  const recorderGateway = serviceList.find((s) => s.id === 'recorder_gateway') ?? null;
  const gameRunning = gateway.known && gateway.gameRunning;
  const recorderRunning = gateway.known && gateway.recorderRunning;

  const gateTone = gatewayRunning ? 'is-warn' : gateway.known ? 'is-ok' : 'is-idle';
  const bandTitle = !gateway.known
    ? gatewayUnknown
      ? 'Gateway status unavailable'
      : 'Gateway status not reported'
    : gameRunning && recorderRunning
      ? 'Game gateway and recorder gateway are both running'
      : gameRunning
        ? `Game gateway is running${gameGateway?.port != null ? ` on port ${gameGateway.port}` : ''}`
        : recorderRunning
          ? `Recorder gateway is running${recorderGateway?.port != null ? ` on port ${recorderGateway.port}` : ''}`
          : 'Both gateways stopped — clone and restore unlocked';
  const bandSub = !gateway.known
    ? 'Blueprint cannot confirm gateway state from the service list; the server still refuses clone and restore while either gateway is running.'
    : gateway.running
      ? 'Stop the running gateway(s) in Services & Builds before cloning or restoring. Inspection and verification stay available.'
      : 'Offline-only operations are safe to run. Clones read the source only; restores create an automatic pre-restore checkpoint first.';

  const filterOptions: { value: ListFilter; label: string; count: number }[] = [
    { value: 'all', label: 'All', count: checkpoints.length },
    { value: 'protected', label: 'Protected', count: protectedCount },
    { value: 'standard', label: 'Standard', count: checkpoints.length - protectedCount },
  ];

  return (
    <div className="arc-page">
      <PageHeader
        eyebrow={undefined}
        title="Archive"
        description="Immutable checkpoints of tester state. Inspect manifests, verify SHA-256 hashes and clone or restore only while both gateways are stopped."
        actions={
          <>
            <button type="button" className="btn btn-sm" onClick={() => refreshAll()} disabled={listState.loading || archiveBlocked}>
              <Icon name="refresh" size={15} />
              {listState.loading && listState.data ? 'Refreshing…' : 'Refresh'}
            </button>
            <button
              type="button"
              className="btn btn-sm btn-primary"
              onClick={() => setDialog({ kind: 'create' })}
              disabled={!canMutate}
              title={
                archiveBlocked
                  ? 'Archive checkpoints capability is unavailable.'
                  : dbMode
                    ? 'Creating local checkpoints fails closed in database mode; database account snapshots are unavailable.'
                  : canMutate
                    ? 'Create a new snapshot of an account'
                    : 'Creating snapshots requires an owner or admin role.'
              }
            >
              <Icon name="plus" size={15} />
              New snapshot
            </button>
          </>
        }
      />

      <CapabilityNotice id="archive_checkpoints" />

      {dbMode ? (
        <InlineAlert tone="warn" icon="ban" compact title="Archive checkpoint mutations fail closed in database mode">
          Local file checkpoint create, clone and restore return <span className="mono">503 DB_MODE_UNAVAILABLE</span> and write nothing locally. Legacy local
          checkpoints remain readable; database account snapshots and recovery are unavailable because Blueprint has no grant on{' '}
          <span className="mono">game.account_snapshots</span> (server-owned).
        </InlineAlert>
      ) : null}

      {archiveBlocked ? (
        <InlineAlert tone="warn" icon="ban" compact title="Archive checkpoints are unavailable in this build">
          {archiveFeature?.note || 'The backend reports archive_checkpoints as unavailable. Checkpoint listing, verification and restore are disabled.'}
        </InlineAlert>
      ) : null}

      <section className={cx('arc-band', gateTone)} aria-label="Archive posture">
        <div className="arc-band-head">
          <span className="arc-band-kicker">
            <span className="arc-band-signal" aria-hidden="true" />
            Offline gateway gate
          </span>
          <span className="arc-band-corner mono">
            {listState.data ? `${fmtNumber(checkpoints.length, true)} checkpoints` : 'Checkpoints —'}
          </span>
        </div>
        <div className="arc-band-body">
          <div className="arc-band-main">
            <h2 className="arc-band-title">{bandTitle}</h2>
            <p className="arc-band-sub">{bandSub}</p>
          </div>
          <div className="arc-gates" role="list" aria-label="Gateway state">
            <div
              role="listitem"
              className={cx('arc-gate', gameGateway ? (gameRunning ? 'is-warn' : 'is-ok') : 'is-idle')}
              title="Game gateway state from the services endpoint. Both gateways must be stopped to clone or restore."
            >
              <span className="arc-gate-label">Game gateway</span>
              <span className="arc-gate-value mono">
                {!gateway.known ? 'Unknown' : gameGateway ? `${gameRunning ? 'Running' : 'Stopped'}${gameGateway.port != null ? ` :${gameGateway.port}` : ''}` : 'Not reported'}
              </span>
            </div>
            <div
              role="listitem"
              className={cx('arc-gate', recorderGateway ? (recorderRunning ? 'is-warn' : 'is-ok') : 'is-idle')}
              title="Recorder gateway state from the services endpoint. Both gateways must be stopped to clone or restore."
            >
              <span className="arc-gate-label">Recorder gateway</span>
              <span className="arc-gate-value mono">
                {!gateway.known ? 'Unknown' : recorderGateway ? `${recorderRunning ? 'Running' : 'Stopped'}${recorderGateway.port != null ? ` :${recorderGateway.port}` : ''}` : 'Not reported'}
              </span>
            </div>
          </div>
        </div>
        <dl className="arc-figures">
          <div className="arc-figure is-gold">
            <dt>Protected</dt>
            <dd className="mono">
              {listState.data ? fmtNumber(protectedCount, true) : '…'}
              <span className="arc-figure-sub">immutable baselines</span>
            </dd>
          </div>
          <div className="arc-figure">
            <dt>Total size</dt>
            <dd className="mono">
              {listState.data ? fmtBytes(totalSize) : '…'}
              <span className="arc-figure-sub">across all checkpoints</span>
            </dd>
          </div>
          {anyResults ? (
            <div className={cx('arc-figure', mismatchCount > 0 ? 'is-bad' : 'is-ok')}>
              <dt>Integrity</dt>
              <dd className="mono">
                {verifiedOk} ok{mismatchCount > 0 ? ` · ${mismatchCount} mismatch` : ''}
                <span className="arc-figure-sub">verified this session</span>
              </dd>
            </div>
          ) : null}
        </dl>
      </section>

      {archiveBlocked ? null : listState.error && !listState.data ? (
        <div className="arc-panel arc-panel-pad">
          <ErrorState error={listState.error} onRetry={() => listState.reload(false)} title="Could not load checkpoints" />
        </div>
      ) : listState.loading && !listState.data ? (
        <div className="arc-panel arc-panel-pad">
          <SkeletonRows rows={6} />
        </div>
      ) : checkpoints.length === 0 ? (
        <div className="arc-panel arc-panel-pad">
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

          <div className="arc-grid">
            <section className="arc-ledger" aria-labelledby="archive-checkpoints-heading">
              <header className="arc-pane-head">
                <div>
                  <div className="arc-eyebrow">Checkpoint ledger</div>
                  <h2 id="archive-checkpoints-heading" className="arc-pane-title">Checkpoints</h2>
                </div>
                <div className="arc-pane-meta">
                  {listState.loadedAt ? <span>Updated {fmtRelative(listState.loadedAt)}</span> : null}
                </div>
              </header>

              <div className="arc-toolbar">
                <div className="search-input arc-search">
                  <Icon name="search" size={15} />
                  <input
                    className="input input-sm"
                    type="search"
                    placeholder="Search name, kind or task…"
                    aria-label="Search checkpoints"
                    value={queryInput}
                    onChange={(e) => setQueryInput(e.target.value)}
                    autoComplete="off"
                    spellCheck={false}
                  />
                  {queryInput ? (
                    <button type="button" className="search-clear" onClick={() => setQueryInput('')} aria-label="Clear checkpoint search">
                      <Icon name="close" size={13} />
                    </button>
                  ) : null}
                </div>
                <div className="arc-seg" role="group" aria-label="Filter checkpoints">
                  {filterOptions.map((opt) => (
                    <button
                      key={opt.value}
                      type="button"
                      className={cx(filter === opt.value && 'is-active')}
                      aria-pressed={filter === opt.value}
                      onClick={() => setFilter(opt.value)}
                    >
                      {opt.label}
                      <span className="arc-seg-count mono">{fmtNumber(opt.count, true)}</span>
                    </button>
                  ))}
                </div>
                <span className="arc-count">
                  {fmtNumber(filtered.length, true)} of {fmtNumber(checkpoints.length, true)}
                </span>
              </div>

              <p className="arc-legend">
                <Icon name="lock" size={12} />
                Protected checkpoints are read-only baseline sources: clone one into a disposable account freely; restoring over a protected checkpoint is blocked.
              </p>

              {filtered.length === 0 ? (
                <div className="arc-list-empty">
                  <EmptyState
                    compact
                    icon="search"
                    title="No checkpoints match"
                    hint="Adjust the search text or filter to see more checkpoints."
                    action={
                      <button type="button" className="btn btn-sm" onClick={clearListFilters}>
                        Clear search and filters
                      </button>
                    }
                  />
                </div>
              ) : (
                <div className="arc-list-scroll">
                  <ul className="arc-list">
                    {filtered.map((cp) => {
                      const isSelected = cp.name === selectedName;
                      const outcome = verifyResults[cp.name];
                      const empty = cp.files === 0 || cp.size_bytes === 0;
                      return (
                        <li
                          className={cx('arc-row', isSelected && 'is-selected', cp.protected && 'is-protected', empty && 'is-empty')}
                          key={cp.name}
                          aria-current={isSelected ? 'true' : undefined}
                        >
                          <div className="arc-row-main">
                            <div className="arc-row-title">
                              <button type="button" className="arc-name" onClick={() => setSelectedName(cp.name)} title={cp.name}>
                                {cp.name}
                              </button>
                              <span className="arc-tags">
                                {cp.protected ? (
                                  <span className="arc-tag is-gold" title="Protected baseline: read-only source. Clone into a disposable account; restore is blocked.">
                                    <Icon name="lock" size={11} />
                                    Protected
                                  </span>
                                ) : null}
                                {isSelected ? <span className="arc-tag is-info">Inspecting</span> : null}
                                {empty ? (
                                  <span className="arc-tag is-warn" title="Checkpoint lists 0 files or 0 bytes — empty or incomplete">
                                    <Icon name="alertTriangle" size={11} />
                                    Empty / incomplete
                                  </span>
                                ) : null}
                                {cp.kind ? <span className="arc-kind">{titleCase(cp.kind)}</span> : null}
                                {outcome ? (
                                  outcome.result.ok ? (
                                    <span className="arc-tag is-ok">
                                      <Icon name="check" size={11} />
                                      Verified
                                    </span>
                                  ) : (
                                    <span className="arc-tag is-bad">
                                      <Icon name="alertTriangle" size={11} />
                                      Mismatch
                                    </span>
                                  )
                                ) : null}
                              </span>
                            </div>
                            <div className="arc-row-meta">
                              <span>
                                <b className="mono">{fmtNumber(cp.files, true)}</b> files
                              </span>
                              <span>
                                <b className="mono">{fmtBytes(cp.size_bytes)}</b> size
                              </span>
                              <span title={cp.created_ms ? fmtDateTime(cp.created_ms) : undefined}>
                                {cp.created_ms ? fmtDateTime(cp.created_ms) : 'Created —'}
                              </span>
                              <span>
                                Task / step{' '}
                                <b className="mono">
                                  {cp.task_id !== null ? `T${text(cp.task_id)}${cp.step_idx !== null ? ` / S${text(cp.step_idx)}` : ''}` : '—'}
                                </b>
                              </span>
                            </div>
                          </div>
                          <div className="arc-row-actions" role="group" aria-label={`${cp.name} actions`}>
                            <button
                              type="button"
                              className={cx('btn btn-sm', isSelected && 'btn-active')}
                              onClick={() => setSelectedName(cp.name)}
                              aria-pressed={isSelected}
                            >
                              <Icon name="eye" size={14} />
                              Inspect
                            </button>
                            <button type="button" className="btn btn-sm" onClick={() => void verify(cp.name)} disabled={verifying !== null}>
                              {verifying === cp.name ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="check" size={14} />}
                              Verify
                            </button>
                          </div>
                        </li>
                      );
                    })}
                  </ul>
                </div>
              )}
            </section>

            <div className="arc-inspector-wrap">
                {!selectedName ? (
                  <div className="arc-inspector arc-inspector-empty">
                    <EmptyState
                      compact
                      icon="archive"
                      title="Select a checkpoint"
                      hint="Choose Inspect on a checkpoint to read its manifest, list files with SHA-256 hashes and verify integrity."
                    />
                  </div>
                ) : detailState.loading && !detail ? (
                  <div className="arc-inspector arc-inspector-pad">
                    <SkeletonRows rows={6} />
                  </div>
                ) : detailState.error && !detail ? (
                  <div className="arc-inspector arc-inspector-pad">
                    <ErrorState error={detailState.error} onRetry={() => detailState.reload(false)} title={`Could not inspect “${selectedName}”`} />
                  </div>
                ) : detail ? (
                  <article className="arc-inspector">
                    <header className="arc-inspector-head">
                      <div className="arc-inspector-title">
                        <div className="arc-eyebrow">Checkpoint dossier</div>
                        <h3 className="arc-detail-name mono" title={detail.name || selectedName || undefined}>
                          {detail.name || selectedName}
                        </h3>
                        <div className="arc-tags">
                          {detail.protected ? (
                            <span className="arc-tag is-gold">
                              <Icon name="lock" size={11} />
                              Protected
                            </span>
                          ) : (
                            <span className="arc-tag is-muted">Unprotected</span>
                          )}
                          {detailEmptyOrZero ? (
                            <span className="arc-tag is-warn" title="Checkpoint lists 0 files or 0 bytes — empty or incomplete">
                              <Icon name="alertTriangle" size={11} />
                              Empty / incomplete
                            </span>
                          ) : null}
                          <span className="arc-tag is-muted mono">{fmtNumber(detail.files.length, true)} files</span>
                          <span className="arc-tag is-muted mono">{fmtBytes(detailSize)}</span>
                        </div>
                      </div>
                      <div className="arc-inspector-head-actions">
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() => void verify(detail.name || selectedName)}
                          disabled={verifying !== null}
                        >
                          {verifying === (detail.name || selectedName) ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="check" size={14} />}
                          Verify integrity
                        </button>
                      </div>
                    </header>

                    <div className="arc-body">
                      {detail.protected ? (
                        <p className="arc-source-note">
                          <Icon name="lock" size={13} />
                          <span>
                            Protected baseline — read-only source. Clone it into a disposable account freely; the source is never modified, replaced or deleted, and
                            protected checkpoints cannot be restored over.
                          </span>
                        </p>
                      ) : null}

                      {detailHasManifest ? (
                        <section className="arc-section" aria-label="Checkpoint manifest summary">
                          <h4 className="arc-subhead">Manifest summary</h4>
                          <dl className="arc-spec">
                            {manifestAccount ? (
                              <div>
                                <dt>Account</dt>
                                <dd className="mono">{manifestAccount}</dd>
                              </div>
                            ) : null}
                            <div>
                              <dt>Kind</dt>
                              <dd>{manifestKind ? titleCase(manifestKind) : '—'}</dd>
                            </div>
                            <div>
                              <dt>Created</dt>
                              <dd title={manifestCreated ? fmtDateTime(manifestCreated) : undefined}>
                                {manifestCreated ? fmtDateTime(manifestCreated) : '—'}
                              </dd>
                            </div>
                            {manifestSource ? (
                              <div>
                                <dt>Source</dt>
                                <dd className="mono">{manifestSource}</dd>
                              </div>
                            ) : null}
                            {manifestSynthetic !== null ? (
                              <div>
                                <dt>Synthetic</dt>
                                <dd>{manifestSynthetic ? 'Yes' : 'No'}</dd>
                              </div>
                            ) : null}
                            {manifestVersion !== null ? (
                              <div>
                                <dt>Format version</dt>
                                <dd className="mono">{fmtNumber(manifestVersion)}</dd>
                              </div>
                            ) : null}
                            {manifestTask !== null ? (
                              <div>
                                <dt>Task</dt>
                                <dd className="mono">{text(manifestTask)}</dd>
                              </div>
                            ) : null}
                            {manifestStep !== null ? (
                              <div>
                                <dt>Step index</dt>
                                <dd className="mono">{text(manifestStep)}</dd>
                              </div>
                            ) : null}
                            {manifestMap !== null ? (
                              <div>
                                <dt>Map</dt>
                                <dd className="mono">{text(manifestMap)}</dd>
                              </div>
                            ) : null}
                            {manifestRole ? (
                              <div>
                                <dt>Role</dt>
                                <dd>{manifestRole}</dd>
                              </div>
                            ) : null}
                          </dl>
                        </section>
                      ) : (
                        <p className="arc-note">
                          <Icon name="info" size={13} /> This checkpoint has no manifest.json; only file hashes from the directory can be inspected.
                        </p>
                      )}

                      <section className="arc-section" aria-label="Integrity verification">
                        <div className="arc-subhead-row">
                          <h4 className="arc-subhead">Integrity</h4>
                          {anyResults ? (
                            <button type="button" className="btn btn-sm btn-ghost" onClick={clearResults}>
                              Clear results
                            </button>
                          ) : null}
                        </div>
                        {selectedOutcome ? (
                          selectedOutcome.result.ok ? (
                            <InlineAlert tone="ok" icon="check" compact title={`Integrity verified ${fmtRelative(selectedOutcome.at)}`}>
                              Every file matches the SHA-256 hash recorded in the checkpoint manifest ({fmtNumber(detail.files.length, true)} files).
                            </InlineAlert>
                          ) : (
                            <div className="stack-sm">
                              <InlineAlert
                                tone="danger"
                                icon="alertTriangle"
                                compact
                                title={`Integrity mismatch — ${selectedOutcome.result.mismatches.length} entr${selectedOutcome.result.mismatches.length === 1 ? 'y' : 'ies'} differ`}
                              >
                                Files no longer match the manifest. Do not restore or clone from this checkpoint until the differences are understood. Checked{' '}
                                {fmtRelative(selectedOutcome.at)}.
                              </InlineAlert>
                              {mismatchRows ? (
                                <div className="arc-table-wrap">
                                  <table className="table table-compact arc-files">
                                    <thead>
                                      <tr>
                                        <th scope="col">File</th>
                                        <th scope="col">Reason</th>
                                        <th scope="col">Expected SHA-256</th>
                                        <th scope="col">Actual SHA-256</th>
                                      </tr>
                                    </thead>
                                    <tbody>
                                      {mismatchRows.map((m, i) => (
                                        <tr key={`${m.name}-${i}`}>
                                          <td className="mono break-all">{m.name}</td>
                                          <td>{m.reason || '—'}</td>
                                          <td className="mono">{m.expected ? <span title={m.expected}>{m.expected.length > 16 ? `${m.expected.slice(0, 16)}…` : m.expected}</span> : '—'}</td>
                                          <td className="mono">{m.actual ? <span title={m.actual}>{m.actual.length > 16 ? `${m.actual.slice(0, 16)}…` : m.actual}</span> : '—'}</td>
                                        </tr>
                                      ))}
                                    </tbody>
                                  </table>
                                </div>
                              ) : (
                                <div className="panel-inset">
                                  <DataValue value={selectedOutcome.result.mismatches} empty="No mismatch detail was returned." />
                                </div>
                              )}
                            </div>
                          )
                        ) : (
                          <p className="arc-note">
                            <Icon name="info" size={13} /> No verification result for this checkpoint yet. Verify integrity hashes every file against the manifest.
                          </p>
                        )}
                      </section>

                      <section className="arc-section" aria-label="Checkpoint files">
                        <h4 className="arc-subhead">
                          Files <span className="arc-count-chip mono">{detail.files.length}</span>
                        </h4>
                        {detail.files.length === 0 ? (
                          <p className="arc-empty-file-note">
                            <Icon name="alertTriangle" size={13} /> This checkpoint lists no files — it is empty or incomplete, so there is nothing to clone or restore.
                          </p>
                        ) : (
                          <div className="arc-table-wrap">
                            <table className="table table-compact arc-files">
                              <thead>
                                <tr>
                                  <th scope="col">File</th>
                                  <th scope="col" className="num">
                                    Size
                                  </th>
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
                      </section>

                      {checkpoints.length > 1 ? (
                        <section className="arc-section" aria-label="Compare with another checkpoint">
                          <h4 className="arc-subhead">Compare</h4>
                          <div className="arc-compare-controls">
                            <label className="sr-only" htmlFor="cp-compare-select">
                              Checkpoint to compare against {(detail.name || selectedName) ?? ''}
                            </label>
                            <select
                              id="cp-compare-select"
                              className="select select-sm"
                              value={compareName}
                              onChange={(e) => {
                                setCompareName(e.target.value);
                                setCompareState({ loading: false, error: null, detail: null });
                              }}
                            >
                              <option value="">Choose a checkpoint…</option>
                              {checkpoints
                                .filter((c) => c.name !== (detail.name || selectedName))
                                .map((c) => (
                                  <option key={c.name} value={c.name}>
                                    {c.name}
                                  </option>
                                ))}
                            </select>
                            <button type="button" className="btn btn-sm" onClick={() => void runCompare()} disabled={!compareName || compareState.loading}>
                              {compareState.loading ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="layers" size={14} />}
                              Compare
                            </button>
                          </div>
                          {compareState.error ? (
                            <InlineAlert tone="warn" compact>
                              Could not load the comparison checkpoint: {compareState.error}
                            </InlineAlert>
                          ) : null}
                          {compareRows ? (
                            <div className="arc-compare-result">
                              <div className="arc-tags">
                                {(() => {
                                  const changed = compareRows.filter((r) => r.status === 'changed').length;
                                  const added = compareRows.filter((r) => r.status === 'added').length;
                                  const removed = compareRows.filter((r) => r.status === 'removed').length;
                                  return (
                                    <>
                                      <span className={cx('arc-tag', changed > 0 ? 'is-warn' : 'is-muted')}>Changed {changed}</span>
                                      <span className={cx('arc-tag', added > 0 ? 'is-info' : 'is-muted')} title={`Files present in ${compareOtherName} but not this checkpoint`}>
                                        Added in other {added}
                                      </span>
                                      <span className={cx('arc-tag', removed > 0 ? 'is-bad' : 'is-muted')} title="Files present in this checkpoint but not the other">
                                        Only here {removed}
                                      </span>
                                      <span className="arc-tag is-muted">Unchanged {compareIdenticalCount}</span>
                                    </>
                                  );
                                })()}
                              </div>
                              {compareRows.length === 0 ? (
                                <InlineAlert tone="ok" icon="check" compact title="Identical file manifests">
                                  Every file name, size and SHA-256 matches “{compareOtherName}”.
                                </InlineAlert>
                              ) : (
                                <div className="arc-table-wrap">
                                  <table className="table table-compact arc-files">
                                    <thead>
                                      <tr>
                                        <th scope="col">File</th>
                                        <th scope="col">Change</th>
                                        <th scope="col">This checkpoint</th>
                                        <th scope="col">{compareOtherName}</th>
                                      </tr>
                                    </thead>
                                    <tbody>
                                      {compareRows.map((r, i) => (
                                        <tr key={`${r.name}-${i}`}>
                                          <td className="mono break-all">{r.name}</td>
                                          <td>
                                            <span className={cx('arc-tag', r.status === 'changed' ? 'is-warn' : r.status === 'added' ? 'is-info' : 'is-bad')}>
                                              {r.status === 'changed' ? 'Changed' : r.status === 'added' ? 'Added' : 'Removed'}
                                            </span>
                                          </td>
                                          <td className="mono nowrap">
                                            {r.mine ? `${fmtBytes(r.mine.size_bytes)} · ${r.mine.sha256 ? r.mine.sha256.slice(0, 10) : '—'}` : '—'}
                                          </td>
                                          <td className="mono nowrap">
                                            {r.other ? `${fmtBytes(r.other.size_bytes)} · ${r.other.sha256 ? r.other.sha256.slice(0, 10) : '—'}` : '—'}
                                          </td>
                                        </tr>
                                      ))}
                                    </tbody>
                                  </table>
                                </div>
                              )}
                            </div>
                          ) : null}
                        </section>
                      ) : null}

                      <details className="disclosure arc-manifest">
                        <summary>
                          <Icon name="file" size={14} />
                          Manifest JSON
                        </summary>
                        <div className="manifest-wrap">
                          <div className="manifest-bar">
                            <span className="arc-manifest-label">checkpoint manifest</span>
                            <CopyButton value={safeJson(detail.manifest)} label="manifest JSON" />
                          </div>
                          <pre className="json-block" tabIndex={0} aria-label="Checkpoint manifest JSON">
                            {safeJson(detail.manifest)}
                          </pre>
                        </div>
                      </details>

                      <div className="arc-actions">
                        <div className="arc-action-buttons">
                          <button
                            type="button"
                            className="btn btn-sm"
                            onClick={() => selectedSummary && setDialog({ kind: 'clone', cp: selectedSummary })}
                            disabled={Boolean(inspectorCloneReason) || !selectedSummary}
                            title={inspectorCloneReason ?? 'Clone this checkpoint into a disposable account (both gateways must be stopped)'}
                          >
                            <Icon name="copy" size={14} />
                            Clone into disposable account…
                          </button>
                          <button
                            type="button"
                            className="btn btn-sm btn-danger-ghost"
                            onClick={() => selectedSummary && setDialog({ kind: 'restore', cp: selectedSummary })}
                            disabled={Boolean(inspectorRestoreReason) || !selectedSummary}
                            title={inspectorRestoreReason ?? 'Restore an account from this checkpoint (both gateways must be stopped)'}
                          >
                            <Icon name="restart" size={14} />
                            Restore account…
                          </button>
                        </div>
                        {inspectorRestoreReason ? (
                          <p className="arc-action-reason">
                            <Icon name="ban" size={12} /> Restore unavailable: {inspectorRestoreReason}
                          </p>
                        ) : null}
                        {inspectorCloneReason ? (
                          <p className="arc-action-reason">
                            <Icon name="ban" size={12} /> Clone unavailable: {inspectorCloneReason}
                          </p>
                        ) : null}
                      </div>
                    </div>
                  </article>
                ) : null}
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
    </div>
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
          Writes <code className="mono">data/checkpoints/&lt;name&gt;/</code> with a manifest and <code className="mono">SHA256SUMS</code>. Existing checkpoints are never overwritten.
        </InlineAlert>

        <Field
          label="Snapshot name"
          htmlFor="cp-name"
          required
          hint="Used as the directory name and checkpoint identifier; choose something descriptive and unique."
          error={name && !nameValid ? 'Invalid name — use 2–64 letters, digits, dots, underscores or hyphens.' : undefined}
        >
          <input
            id="cp-name"
            className="input mono"
            data-autofocus
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="e.g. pre_event_20261227"
            autoComplete="off"
            spellCheck={false}
            maxLength={64}
          />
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
          <input
            id="cp-kind"
            className="input mono"
            type="text"
            value={kind}
            onChange={(e) => setKind(e.target.value)}
            placeholder="manual"
            autoComplete="off"
            spellCheck={false}
            maxLength={32}
          />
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

function GateRow({ gateway, gatewayRunning }: { gateway: GatewayState; gatewayRunning: boolean }) {
  return (
    <div className="arc-dialog-gate">
      <span className="arc-dialog-label">Gateways</span>
      {gateway.known ? (
        <Pill tone={gatewayRunning ? 'warn' : 'ok'} dot>
          {gatewayRunning
            ? `${gateway.label} running${gateway.port ? ` on port ${gateway.port}` : ''}`
            : 'Game gateway and recorder gateway stopped'}
        </Pill>
      ) : (
        <Pill tone="warn" dot>
          Unknown
        </Pill>
      )}
    </div>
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
  cp: CheckpointSummaryExt;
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
  const immutable = isImmutableSource(cp);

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
      title={`Clone “${cp.name}” into a disposable account?`}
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
          Cloning replaces the target account&apos;s live saves with this checkpoint. The target must be a <strong>disposable account</strong> prefixed{' '}
          <code className="mono">qa_</code>, <code className="mono">cp_</code> or <code className="mono">auto_</code>; real player accounts are refused by the server.
        </InlineAlert>

        <div className="arc-dialog-summary">
          <div className="arc-dialog-summary-head">
            <span className="arc-dialog-label">Source checkpoint</span>
            {immutable ? (
              <span className="arc-tag is-gold">
                <Icon name="lock" size={11} />
                {cp.protected ? 'Protected · immutable source' : 'Immutable source'}
              </span>
            ) : (
              <span className="arc-tag is-muted">Read-only source</span>
            )}
          </div>
          <div className="arc-dialog-name mono">{cp.name}</div>
          <div className="arc-dialog-facts">
            <span>
              <b className="mono">{fmtNumber(cp.files, true)}</b> files
            </span>
            <span>
              <b className="mono">{fmtBytes(cp.size_bytes)}</b>
            </span>
            <span>{cp.created_ms ? fmtDateTime(cp.created_ms) : 'Created —'}</span>
            {cp.kind ? <span>{titleCase(cp.kind)}</span> : null}
          </div>
        </div>

        {immutable ? (
          <p className="arc-source-note">
            <Icon name="lock" size={13} />
            <span>
              Blueprint reads this checkpoint as an immutable source. It is never written, replaced or deleted — only the disposable target account changes.
            </span>
          </p>
        ) : (
          <p className="arc-note">
            <Icon name="info" size={13} /> The source checkpoint is only read during a clone; only the disposable target account is written.
          </p>
        )}

        <GateRow gateway={gateway} gatewayRunning={gatewayRunning} />

        {gatewayUnknown && !gatewayRunning ? (
          <InlineAlert tone="info" compact>
            Gateway status could not be confirmed from the service list. The server still refuses the clone while either the game gateway or recorder gateway is running.
          </InlineAlert>
        ) : null}

        <div>
          <div className="field-label">
            Clone target account <span className="field-req" aria-hidden="true">*</span>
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
            placeholder="Pick a disposable account or type a new qa_/cp_/auto_ name…"
            ariaLabel="Choose or type the disposable clone target account"
          />
          {target && targetIssue ? <div className="field-error">{targetIssue}</div> : null}
          <p className="field-hint">
            Disposable accounts only — prefix <code className="mono">qa_</code>, <code className="mono">cp_</code> or <code className="mono">auto_</code>. Existing accounts
            appear in the list; new disposable names can be typed.
          </p>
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
  cp: CheckpointSummaryExt;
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
  const blockedReason = gatewayNote ?? issue ?? (cp.protected ? 'Protected checkpoints cannot be restored over.' : null);
  const disabled = Boolean(gatewayNote) || Boolean(issue) || cp.protected;

  const submit = async () => {
    if (busy || issue || gatewayNote || cp.protected) return;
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
      title={`Restore “${cp.name}” into a live account?`}
      tone="danger"
      confirmWord="RESTORE"
      confirmLabel="Restore checkpoint"
      busy={busy}
      error={error}
      disabled={disabled}
      disabledNote={disabled ? blockedReason ?? undefined : undefined}
      onCancel={() => {
        if (!busy) onClose();
      }}
      onConfirm={() => void submit()}
      size="md"
    >
      <div className="stack-sm">
        <InlineAlert tone="danger" compact icon="alertTriangle" title="Overwrites the account's current save state">
          Restoring replaces the account&apos;s live saves with this checkpoint. Blueprint creates an automatic <strong>pre-restore checkpoint</strong> first and records an audit
          entry, but anything written after the checkpoint is lost from the live account.
        </InlineAlert>

        <div className="arc-dialog-summary">
          <div className="arc-dialog-summary-head">
            <span className="arc-dialog-label">Source checkpoint</span>
            {cp.protected ? (
              <span className="arc-tag is-gold">
                <Icon name="lock" size={11} />
                Protected · cannot restore
              </span>
            ) : (
              <span className="arc-tag is-muted">Read-only source</span>
            )}
          </div>
          <div className="arc-dialog-name mono">{cp.name}</div>
          <div className="arc-dialog-facts">
            <span>
              <b className="mono">{fmtNumber(cp.files, true)}</b> files
            </span>
            <span>
              <b className="mono">{fmtBytes(cp.size_bytes)}</b>
            </span>
            <span>{cp.created_ms ? `${fmtDateTime(cp.created_ms)} (${fmtRelative(cp.created_ms)})` : 'Created —'}</span>
            {cp.kind ? <span>{titleCase(cp.kind)}</span> : null}
          </div>
        </div>

        <p className="arc-note">
          <Icon name="shield" size={13} /> Safeguard: a <span className="mono">pre_restore_&lt;account&gt;_&lt;timestamp&gt;</span> checkpoint is created automatically when
          the target account has existing saves.
        </p>

        <GateRow gateway={gateway} gatewayRunning={gatewayRunning} />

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
          <p className="field-hint">Live saves for this account are replaced by the checkpoint contents.</p>
        </div>
      </div>
    </ConfirmDialog>
  );
}

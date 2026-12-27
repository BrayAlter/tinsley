import { Fragment, useMemo, useState } from 'react';
import { api, downloadPostJson, toApiError } from '../api';
import { useAsync } from '../hooks';
import { normalizeFoundrySummary, pickBlockers, pickRecordings } from '../normalize';
import type { FoundryBlocker, FoundryRecording, FoundrySummary } from '../types';
import { cx, fileStamp, fmtBytes, fmtDateTime, fmtNumber, fmtRelative, humanKey, shortSha, text, toNum } from '../format';
import { useCapability } from '../session';
import { Icon } from '../components/Icons';
import { DataValue, JsonBlock } from '../components/DataValue';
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
  Skeleton,
  SkeletonRows,
} from '../components/ui';

/* ------------------------------------------------------------------ */
/* Local view types & helpers (presentation only — no data invention)  */
/* ------------------------------------------------------------------ */

type Rec = Record<string, unknown>;

function asRec(value: unknown): Rec {
  return value && typeof value === 'object' && !Array.isArray(value) ? (value as Rec) : {};
}

function asArr(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

interface BlockerRow extends FoundryBlocker {
  missing_mechanism: string;
  existing_evidence: string;
  why_speculation_required: string;
  additional_evidence_needed: string;
  alpha_impact: string;
}

function readBlockerList(raw: unknown): unknown[] | null {
  if (Array.isArray(raw)) return raw;
  if (raw && typeof raw === 'object') {
    for (const key of ['blockers', 'rows', 'entries', 'items']) {
      const value = (raw as Rec)[key];
      if (Array.isArray(value)) return value;
    }
  }
  return null;
}

/** Keeps the extra registry columns reported by /api/foundry/blockers when present. */
function enrichBlockers(base: FoundryBlocker[], raw: unknown): BlockerRow[] {
  const list = readBlockerList(raw);
  return base.map((b, i) => {
    const source = list && list.length === base.length ? list[i] : null;
    const r = source && typeof source === 'object' && !Array.isArray(source) ? (source as Rec) : {};
    return {
      ...b,
      missing_mechanism: text(r.missing_mechanism),
      existing_evidence: text(r.existing_evidence),
      why_speculation_required: text(r.why_speculation_required),
      additional_evidence_needed: text(r.additional_evidence_needed),
      alpha_impact: text(r.alpha_impact),
    };
  });
}

function blockerExtras(b: BlockerRow): { label: string; value: string }[] {
  const rows: { label: string; value: string }[] = [];
  const note = b.note.trim();
  const push = (label: string, value: string, skipIfNote = false) => {
    const v = value.trim();
    if (!v || (skipIfNote && v === note)) return;
    rows.push({ label, value: v });
  };
  push('Missing mechanism', b.missing_mechanism, true);
  push('Existing evidence', b.existing_evidence);
  push('Why speculation is required', b.why_speculation_required);
  push('Additional evidence needed', b.additional_evidence_needed);
  push('Alpha impact', b.alpha_impact);
  return rows;
}

function severityTone(severity: string): 'ok' | 'warn' | 'danger' | 'muted' | 'info' {
  const s = severity.trim().toLowerCase();
  if (!s) return 'muted';
  if (/^p0\b|block|crit|high|fail|broken|open/.test(s)) return 'danger';
  if (/^p1\b|warn|medium|partial|evid|pending|progress/.test(s)) return 'warn';
  if (/^p2\b|low|minor/.test(s)) return 'muted';
  if (/resolved|closed|fixed|done|ok|pass/.test(s)) return 'ok';
  if (/info|note/.test(s)) return 'info';
  return 'muted';
}

function compatStatusTone(status: string): 'ok' | 'warn' | 'danger' | 'muted' | 'info' {
  const s = status.trim().toLowerCase();
  if (!s) return 'muted';
  if (/not_applicable|client_driven/.test(s)) return 'info';
  if (/partial/.test(s)) return 'warn';
  if (/not_implemented|unsupported|missing|fail|block/.test(s)) return 'danger';
  if (/insufficient|unverified|unknown|pending|evidence/.test(s)) return 'warn';
  if (/implemented|verified|auto_tested|pass/.test(s)) return 'ok';
  return 'muted';
}

function statusLabel(status: string): string {
  const s = status.trim();
  if (!s) return 'Not recorded';
  return s.replace(/_/g, ' ').replace(/^./, (c) => c.toUpperCase());
}

function statusPhrase(status: string): string {
  const s = status.trim().toLowerCase();
  if (!s) return 'status not recorded';
  if (s === 'implemented_auto_tested') return 'implemented and auto-tested';
  if (s === 'insufficient_evidence') return 'with insufficient evidence';
  if (s === 'partially_implemented') return 'partially implemented';
  if (s === 'not_applicable_client_driven') return 'not applicable (client-driven)';
  return statusLabel(status).toLowerCase();
}

function statusShort(status: string): string {
  const s = status.trim().toLowerCase();
  if (s === 'implemented_auto_tested') return 'auto-tested';
  if (s === 'insufficient_evidence') return 'insufficient evidence';
  if (s === 'partially_implemented') return 'partial';
  if (s === 'not_applicable_client_driven') return 'client-driven';
  return statusLabel(status).toLowerCase();
}

function countLabel(value: number, singular: string, plural = `${singular}s`): string {
  return `${fmtNumber(value, true)} ${value === 1 ? singular : plural}`;
}

/* ------------------------------------------------------------------ */
/* Compatibility report parsing (structured view with honest fallback)  */
/* ------------------------------------------------------------------ */

interface CompatTarget {
  id: string;
  status: string;
  implementation: string;
  evidence: string;
  verification: string;
  actionCount: number | null;
  questCount: number | null;
  questIds: unknown[];
  stepSample: unknown[];
  paramSample: unknown[];
  sourceRefs: unknown[];
  extra: { key: string; value: unknown }[];
}

interface CompatCondition {
  id: string;
  status: string;
  implementation: string;
  definitionCount: number | null;
  taskCount: number | null;
  definitionSample: unknown[];
  taskSample: unknown[];
  extra: { key: string; value: unknown }[];
}

interface CompatModel {
  schemaVersion: string;
  counts: { key: string; value: unknown }[];
  targets: CompatTarget[];
  statusSummary: { status: string; count: number }[];
  conditions: CompatCondition[];
  unsupportedTargets: unknown[];
  unsupportedConditions: unknown[];
  integrity: { key: string; value: number }[];
  sections: { key: string; value: unknown }[];
  sources: unknown;
  sourcesPresent: boolean;
  quests: unknown[] | null;
}

const TARGET_KEYS = new Set([
  'status',
  'implementation',
  'evidence',
  'verification',
  'action_count',
  'quest_count',
  'quest_ids',
  'step_ids_sample',
  'params_sample',
  'source_refs',
]);

const CONDITION_KEYS = new Set(['status', 'implementation', 'def_count', 'task_count', 'definition_ids_sample', 'task_ids_sample']);

const HANDLED_TOP_KEYS = new Set([
  'schema_version',
  'sources',
  'counts',
  'server_target_types',
  'unsupported_server_target_types',
  'condition_types',
  'unsupported_condition_types',
  'reference_integrity',
  'mind_palace',
  'temporary_characters',
  'feature_unlock_inventory',
  'quests',
  'matrix_notes',
  'target_types_inventory',
]);

const DETAIL_TOP_KEYS = ['reference_integrity', 'temporary_characters', 'mind_palace', 'feature_unlock_inventory', 'matrix_notes', 'target_types_inventory'];

function parseCompat(raw: unknown): CompatModel | null {
  const r = asRec(raw);
  const recognized = ['server_target_types', 'counts', 'condition_types', 'quests', 'reference_integrity', 'schema_version', 'sources'].some((k) => k in r);
  if (!recognized) return null;

  const targets: CompatTarget[] = Object.entries(asRec(r.server_target_types)).map(([id, value]) => {
    const tv = asRec(value);
    const extra: { key: string; value: unknown }[] = [];
    for (const [k, v] of Object.entries(tv)) {
      if (!TARGET_KEYS.has(k) && v !== undefined) extra.push({ key: k, value: v });
    }
    return {
      id,
      status: text(tv.status),
      implementation: text(tv.implementation),
      evidence: text(tv.evidence),
      verification: text(tv.verification),
      actionCount: toNum(tv.action_count),
      questCount: toNum(tv.quest_count),
      questIds: asArr(tv.quest_ids),
      stepSample: asArr(tv.step_ids_sample),
      paramSample: asArr(tv.params_sample),
      sourceRefs: asArr(tv.source_refs),
      extra,
    };
  });

  const statusMap = new Map<string, number>();
  for (const t of targets) {
    const key = t.status.trim() || 'Unspecified';
    statusMap.set(key, (statusMap.get(key) ?? 0) + 1);
  }
  const statusSummary = Array.from(statusMap.entries())
    .map(([status, count]) => ({ status, count }))
    .sort((a, b) => b.count - a.count || a.status.localeCompare(b.status));

  const conditions: CompatCondition[] = Object.entries(asRec(r.condition_types)).map(([id, value]) => {
    const cv = asRec(value);
    const extra: { key: string; value: unknown }[] = [];
    for (const [k, v] of Object.entries(cv)) {
      if (!CONDITION_KEYS.has(k) && v !== undefined) extra.push({ key: k, value: v });
    }
    return {
      id,
      status: text(cv.status),
      implementation: text(cv.implementation),
      definitionCount: toNum(cv.def_count),
      taskCount: toNum(cv.task_count),
      definitionSample: asArr(cv.definition_ids_sample),
      taskSample: asArr(cv.task_ids_sample),
      extra,
    };
  });

  const integrity: { key: string; value: number }[] = [];
  for (const [key, value] of Object.entries(asRec(r.reference_integrity))) {
    if (!/_count$/.test(key)) continue;
    const n = toNum(value);
    if (n !== null) integrity.push({ key: key.replace(/_count$/, ''), value: n });
  }

  const sections: { key: string; value: unknown }[] = [];
  const pushSection = (key: string, value: unknown) => {
    if (value === undefined || value === null) return;
    sections.push({ key, value });
  };
  for (const key of DETAIL_TOP_KEYS) {
    if (key in r) pushSection(key, r[key]);
  }
  for (const [key, value] of Object.entries(r)) {
    if (!HANDLED_TOP_KEYS.has(key) && key !== 'schema_version') pushSection(key, value);
  }

  const countsRaw = asRec(r.counts);

  return {
    schemaVersion: text(r.schema_version),
    counts: Object.entries(countsRaw).map(([key, value]) => ({ key, value })),
    targets,
    statusSummary,
    conditions,
    unsupportedTargets: asArr(r.unsupported_server_target_types),
    unsupportedConditions: asArr(r.unsupported_condition_types),
    integrity,
    sections,
    sources: r.sources,
    sourcesPresent: Object.keys(asRec(r.sources)).length > 0,
    quests: Array.isArray(r.quests) ? r.quests : null,
  };
}

function jsonText(value: unknown): string {
  try {
    return JSON.stringify(value, null, 2) ?? 'null';
  } catch {
    return String(value);
  }
}

interface FoundryData {
  summary: FoundrySummary;
  blockers: BlockerRow[];
  recordings: FoundryRecording[];
}

export function FoundryPage() {
  const toast = useToast();
  const { blocked: foundryBlocked } = useCapability('foundry');
  const state = useAsync<FoundryData>(async (signal) => {
    const [summaryRaw, blockersRaw, recordingsRaw] = await Promise.all([
      api<unknown>('/api/foundry/summary', { signal }),
      api<unknown>('/api/foundry/blockers', { signal }).catch(() => null),
      api<unknown>('/api/foundry/recordings', { signal }).catch(() => null),
    ]);
    const summary = normalizeFoundrySummary(summaryRaw);
    const baseBlockers = pickBlockers(blockersRaw, summary.blockers);
    return {
      summary,
      blockers: enrichBlockers(baseBlockers, blockersRaw),
      recordings: pickRecordings(recordingsRaw, summary.recordings),
    };
  }, []);
  const [exporting, setExporting] = useState(false);
  const [blockerSev, setBlockerSev] = useState('all');
  const [expandedBlockers, setExpandedBlockers] = useState<Set<number>>(new Set());
  const [expandedTargets, setExpandedTargets] = useState<Set<string>>(new Set());
  const [showAllTargets, setShowAllTargets] = useState(false);
  const [recQuery, setRecQuery] = useState('');
  const [recKind, setRecKind] = useState('all');

  const data = state.data;
  const compat = data?.summary.compat ?? null;

  const exportBundle = async () => {
    if (exporting) return;
    setExporting(true);
    try {
      await downloadPostJson('/api/foundry/diagnostic-bundle', {}, `blueprint-diagnostic-bundle-${fileStamp()}.json`);
      toast.push(
        'Diagnostic bundle downloaded: overview, capabilities, services, recent audit, bounded redacted logs, dataset metadata and blockers — no raw secrets or saves.',
        'ok',
        'Bundle exported',
      );
    } catch (err) {
      toast.push(toApiError(err).message, 'danger', 'Export failed');
    } finally {
      setExporting(false);
    }
  };

  const compatModel = useMemo(() => parseCompat(compat), [compat]);

  const blockerCounts = useMemo(() => {
    const map = new Map<string, number>();
    for (const b of data?.blockers ?? []) {
      const key = b.severity.trim() || 'Unspecified';
      map.set(key, (map.get(key) ?? 0) + 1);
    }
    return Array.from(map.entries());
  }, [data]);

  const visibleBlockers = useMemo(() => {
    const rows = data?.blockers ?? [];
    return rows
      .map((b, index) => ({ b, index }))
      .filter(({ b }) => blockerSev === 'all' || (b.severity.trim() || 'Unspecified') === blockerSev);
  }, [data, blockerSev]);

  const datasetsMeta = useMemo(() => {
    const list = data?.summary.datasets ?? [];
    return {
      count: list.length,
      hashed: list.filter((d) => Boolean(d.sha256)).length,
      totalBytes: list.reduce((sum, d) => sum + (Number.isFinite(d.size_bytes) ? d.size_bytes : 0), 0),
    };
  }, [data]);

  const recordings = useMemo(() => data?.recordings ?? [], [data]);
  const recordingsMeta = useMemo(() => {
    const kindCounts = new Map<string, number>();
    let totalBytes = 0;
    for (const r of recordings) {
      const kind = r.kind || 'recording';
      kindCounts.set(kind, (kindCounts.get(kind) ?? 0) + 1);
      totalBytes += Number.isFinite(r.size_bytes) ? r.size_bytes : 0;
    }
    const kinds = Array.from(kindCounts.entries()).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    return { totalBytes, kinds, total: recordings.length };
  }, [recordings]);

  const filteredRecordings = useMemo(() => {
    const needle = recQuery.trim().toLowerCase();
    return recordings.filter((r) => {
      if (recKind !== 'all' && (r.kind || 'recording') !== recKind) return false;
      if (!needle) return true;
      return `${r.name} ${r.kind}`.toLowerCase().includes(needle);
    });
  }, [recordings, recQuery, recKind]);

  const toggleBlocker = (index: number) => {
    setExpandedBlockers((prev) => {
      const next = new Set(prev);
      if (next.has(index)) next.delete(index);
      else next.add(index);
      return next;
    });
  };

  const toggleTarget = (key: string) => {
    setExpandedTargets((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  const header = (
    <PageHeader
      eyebrow=""
      title="Foundry"
      description="Dataset integrity, compatibility evidence, blockers, recordings and diagnostics."
      actions={
        <>
          <button type="button" className="btn btn-sm" onClick={() => state.reload(true)} disabled={state.loading}>
            <Icon name="refresh" size={15} />
            {state.loading && data ? 'Refreshing…' : 'Refresh'}
          </button>
          <button type="button" className="btn btn-sm btn-primary" onClick={() => void exportBundle()} disabled={exporting || foundryBlocked}>
            {exporting ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="download" size={15} />}
            {exporting ? 'Building bundle…' : 'Export diagnostic bundle'}
          </button>
        </>
      }
    />
  );

  if (state.loading && !data) {
    return (
      <div className="fnd-page">
        {header}
        <div className="fnd-posture" aria-hidden="true">
          {Array.from({ length: 5 }, (_, i) => (
            <div className="fnd-posture-cell" key={i}>
              <Skeleton className="sk-w-40" />
              <Skeleton className="sk-w-60 sk-h-14 sk-mt-sm" />
              <Skeleton className="sk-w-40" />
            </div>
          ))}
        </div>
        <div className="fnd-top-grid">
          <div className="fnd-col">
            <div className="card">
              <SkeletonRows rows={8} />
            </div>
          </div>
          <div className="fnd-col">
            <div className="card">
              <SkeletonRows rows={4} />
            </div>
            <div className="card">
              <SkeletonRows rows={4} />
            </div>
          </div>
        </div>
        <div className="fnd-col">
          <div className="card">
            <SkeletonRows rows={6} />
          </div>
          <div className="card">
            <SkeletonRows rows={4} />
          </div>
        </div>
      </div>
    );
  }

  if (!data) {
    return (
      <div className="fnd-page">
        {header}
        <ErrorState error={state.error} onRetry={() => state.reload(false)} title="Could not load Foundry summary" />
      </div>
    );
  }

  const { summary, blockers } = data;
  const targets = compatModel?.targets ?? [];
  const statusSummary = compatModel?.statusSummary ?? [];
  const topStatuses = statusSummary.slice(0, 2);
  const integrityOk = (compatModel?.integrity.length ?? 0) > 0 && (compatModel?.integrity ?? []).every((item) => item.value === 0);
  const hasAnyBlocker = blockers.length > 0;
  const p0Count = blockers.filter((b) => /^p0\b/i.test(b.severity.trim())).length;
  const severeCount = blockers.filter((b) => severityTone(b.severity) === 'danger').length;
  const compatStatusText = compatModel
    ? targets.length > 0
      ? `${fmtNumber(targets.length, true)} target types tracked`
      : compatModel.counts.length > 0
        ? `${fmtNumber(compatModel.counts.length, true)} coverage metrics`
        : 'Report present'
    : compat === null || compat === undefined || compat === ''
      ? 'Not reported'
      : 'Unstructured report';
  const compatSummaryText = compatModel && topStatuses.length > 0
    ? `${statusSummary.map((s) => `${fmtNumber(s.count, true)} ${statusShort(s.status)}`).join(' · ')}`
    : compatModel
      ? `${fmtNumber(compatModel.conditions.length, true)} condition types · ${fmtNumber(compatModel.integrity.length, true)} integrity checks`
      : 'No compatibility summary returned';
  const compatSentence = compatModel && targets.length > 0
    ? `${fmtNumber(targets.length, true)} server target types tracked: ${statusSummary.map((s) => `${fmtNumber(s.count, true)} ${statusPhrase(s.status)}`).join(', ')}.${
        compatModel.unsupportedTargets.length > 0 ? ` The report also lists ${fmtNumber(compatModel.unsupportedTargets.length, true)} unsupported target types.` : ''
      }`
    : null;
  const visibleTargets = showAllTargets ? targets : targets.slice(0, 8);

  return (
    <div className="fnd-page">
      {header}

      <CapabilityNotice id="foundry" />

      {state.error ? (
        <InlineAlert tone="warn" compact>
          Refresh failed — showing the last successful snapshot: {state.error.message}
        </InlineAlert>
      ) : null}

      {/* Build posture */}
      <section className="fnd-posture" aria-label="Build posture">
        <div className="fnd-posture-cell fnd-posture-commit">
          <span className="fnd-posture-label">Build commit (embedded at build)</span>
          <span className="fnd-posture-value is-mono">
            {summary.commit ? (
              <>
                <span title={summary.commit}>{shortSha(summary.commit, 14)}</span>
                <CopyButton value={summary.commit} label="commit" />
              </>
            ) : (
              <span className="fnd-posture-missing">Not reported</span>
            )}
          </span>
          <span className="fnd-posture-sub">
            {summary.branch ? (
              <>
                Branch <span className="mono fnd-posture-branch">{summary.branch}</span>
              </>
            ) : (
              'Branch not reported'
            )}
          </span>
        </div>

        <div className="fnd-posture-cell">
          <span className="fnd-posture-label">Datasets</span>
          <span className="fnd-posture-value">{fmtNumber(datasetsMeta.count, true)}</span>
          <span className="fnd-posture-sub">
            {datasetsMeta.count > 0
              ? `${fmtBytes(datasetsMeta.totalBytes)} listed · ${fmtNumber(datasetsMeta.hashed, true)}/${fmtNumber(datasetsMeta.count, true)} hashed`
              : 'No datasets listed'}
          </span>
        </div>

        <div className="fnd-posture-cell">
          <span className="fnd-posture-label">Compatibility</span>
          <span className={cx('fnd-posture-value', compatModel && targets.length > 0 ? '' : 'is-text', !compatModel && 'is-muted')}>
            {compatModel && targets.length > 0 ? (
              <>
                {fmtNumber(targets.length, true)}
                <span className="fnd-posture-unit">types</span>
              </>
            ) : (
              compatStatusText
            )}
          </span>
          <span className="fnd-posture-sub">{compatSummaryText}</span>
        </div>

        <div className="fnd-posture-cell">
          <span className="fnd-posture-label">Evidence blockers</span>
          <span className={cx('fnd-posture-value', hasAnyBlocker && severeCount > 0 && 'is-danger')}>{fmtNumber(blockers.length, true)}</span>
          <span className="fnd-posture-sub">
            {hasAnyBlocker ? (
              <span className="fnd-posture-breakdown">
                {blockerCounts.map(([sev, count], i) => {
                  const tone = severityTone(sev === 'Unspecified' ? '' : sev);
                  return (
                    <Fragment key={sev}>
                      {i > 0 ? <span className="fnd-posture-sep"> · </span> : null}
                      <span className={cx(tone === 'danger' && 'is-danger', tone === 'warn' && 'is-warn')}>
                        {sev} {fmtNumber(count, true)}
                      </span>
                    </Fragment>
                  );
                })}
              </span>
            ) : (
              'No rows reported'
            )}
          </span>
        </div>

        <div className="fnd-posture-cell">
          <span className="fnd-posture-label">Recordings</span>
          <span className="fnd-posture-value">{fmtNumber(recordingsMeta.total, true)}</span>
          <span className="fnd-posture-sub">
            {recordingsMeta.total > 0
              ? `${fmtBytes(recordingsMeta.totalBytes)} listed${recordingsMeta.kinds.length > 0 ? ` · ${countLabel(recordingsMeta.kinds.length, 'kind')}` : ''}`
              : 'No recordings listed'}
          </span>
        </div>
      </section>

      <div className="fnd-top-grid">
        <div className="fnd-col">
          {/* Evidence blockers */}
          <Card
            className="fnd-card fnd-card-blockers"
            title="Evidence blockers"
            flush
            actions={p0Count > 0 ? <Pill tone="danger" dot mono>{p0Count} P0</Pill> : undefined}
          >
            {!hasAnyBlocker ? (
              <div className="pad">
                <InlineAlert tone="ok" compact icon="check">
                  No evidence blockers are reported in the blocker registry.
                </InlineAlert>
              </div>
            ) : (
              <>
                {severeCount > 0 ? (
                  <div className="blocker-p0-summary" role="note">
                    <Icon name="alertTriangle" size={15} />
                    <span>
                      <strong>
                        {p0Count > 0
                          ? `${p0Count} P0 ${p0Count === 1 ? 'blocker' : 'blockers'}`
                          : `${severeCount} critical ${severeCount === 1 ? 'blocker' : 'blockers'}`}
                      </strong>{' '}
                      recorded in the registry — highlighted below.
                    </span>
                  </div>
                ) : null}
                {blockerCounts.length > 1 ? (
                  <div className="foundry-filters" role="group" aria-label="Filter blockers by severity">
                    <span className="foundry-filters-label">Severity</span>
                    <button
                      type="button"
                      className={cx('foundry-filter-chip', blockerSev === 'all' && 'is-active')}
                      aria-pressed={blockerSev === 'all'}
                      onClick={() => setBlockerSev('all')}
                    >
                      All <span className="foundry-filter-count mono">{fmtNumber(blockers.length, true)}</span>
                    </button>
                    {blockerCounts.map(([sev, count]) => (
                      <button
                        key={sev}
                        type="button"
                        className={cx(
                          'foundry-filter-chip',
                          blockerSev === sev && 'is-active',
                          severityTone(sev === 'Unspecified' ? '' : sev) === 'danger' && 'is-severe',
                        )}
                        aria-pressed={blockerSev === sev}
                        onClick={() => setBlockerSev(sev)}
                      >
                        {sev} <span className="foundry-filter-count mono">{fmtNumber(count, true)}</span>
                      </button>
                    ))}
                  </div>
                ) : null}

                <ul className="blocker-list">
                  {visibleBlockers.map(({ b, index }) => {
                    const open = expandedBlockers.has(index);
                    const extras = blockerExtras(b);
                    return (
                      <li key={index} className={cx('blocker-item', open && 'is-open', severityTone(b.severity) === 'danger' && 'is-severe')}>
                        <div className="blocker-row">
                          <div className="blocker-head">
                            {b.severity ? (
                              <Pill tone={severityTone(b.severity)} dot>
                                {b.severity}
                              </Pill>
                            ) : (
                              <Pill tone="muted">—</Pill>
                            )}
                            <span className="blocker-system">{b.system || 'Unspecified system'}</span>
                            {extras.length > 0 ? (
                              <button
                                type="button"
                                className="link-btn blocker-toggle"
                                aria-expanded={open}
                                onClick={() => toggleBlocker(index)}
                              >
                                {open ? 'Hide evidence' : 'Evidence & impact'}
                                <Icon name={open ? 'chevronDown' : 'chevronRight'} size={14} />
                              </button>
                            ) : null}
                          </div>
                          {b.affected ? <div className="blocker-affected">{b.affected}</div> : null}
                          {b.note ? <p className="blocker-note">{b.note}</p> : null}
                        </div>
                        {open && extras.length > 0 ? (
                          <dl className="blocker-detail">
                            {extras.map((field) => (
                              <div className="blocker-detail-row" key={field.label}>
                                <dt>{field.label}</dt>
                                <dd>{field.value}</dd>
                              </div>
                            ))}
                          </dl>
                        ) : null}
                      </li>
                    );
                  })}
                </ul>

                <div className="table-note">
                  <Icon name="info" size={14} />
                  Parsed from the evidence blocker registry. Rows are shown as recorded — Blueprint does not reinterpret severity or scope.
                </div>
              </>
            )}
          </Card>
        </div>

        <div className="fnd-col fnd-side">
          {/* Diagnostic bundle */}
          <Card title="Diagnostic bundle" className="fnd-card fnd-card-bundle">
            <div className="fnd-bundle">
              <div className="fnd-bundle-mark" aria-hidden="true">
                <Icon name="download" size={18} />
              </div>
              <div className="fnd-bundle-content">
                <p className="fnd-bundle-text">
                  One JSON file with overview, capabilities, service posture, recent audit, bounded logs, dataset metadata, compatibility report and blockers.
                </p>
                <div className="fnd-bundle-safe">
                  <Icon name="shield" size={15} />
                  <span>Secrets and save files are never included.</span>
                </div>
                <p className="fnd-bundle-file">
                  Exported from the page header as <code className="mono">blueprint-diagnostic-bundle-&lt;timestamp&gt;.json</code>.
                </p>
              </div>
            </div>
          </Card>

          {/* Documentation */}
          <Card title="Documentation" className="fnd-card" actions={<span className="meta-stamp mono">{countLabel(summary.docs.length, 'file')}</span>}>
            {summary.docs.length === 0 ? (
              <p className="muted-text">No documentation files are listed by the Foundry.</p>
            ) : (
              <>
                <ul className="doc-list">
                  {summary.docs.map((doc, i) => (
                    <li key={`${doc}-${i}`}>
                      <span className="doc-icon" aria-hidden="true">
                        <Icon name="file" size={14} />
                      </span>
                      <span className="doc-path mono" title={doc}>
                        {doc}
                      </span>
                      <CopyButton value={doc} label={`path ${doc}`} />
                    </li>
                  ))}
                </ul>
                {summary.docs.length > 8 ? (
                  <p className="doc-scroll-hint">Scroll the list to browse all {fmtNumber(summary.docs.length, true)} files.</p>
                ) : null}
              </>
            )}
          </Card>
        </div>
      </div>

      <div className="fnd-col fnd-wide">
          {/* Compatibility report */}
          <Card
            className="fnd-card fnd-card-compat"
            title="Compatibility report"
            actions={
              compat !== null && compat !== undefined && compat !== '' ? (
                <div className="compat-actions">
                  {compatModel?.schemaVersion ? <span className="meta-stamp mono">schema v{compatModel.schemaVersion}</span> : null}
                  <CopyButton value={jsonText(compat)} label="compatibility report JSON" />
                </div>
              ) : undefined
            }
          >
            {compat === null || compat === undefined || compat === '' ? (
              <EmptyState
                compact
                icon="layers"
                title="No compatibility report"
                hint="The Foundry did not return a compatibility summary. Nothing is inferred in its place."
              />
            ) : !compatModel ? (
              <div className="compat">
                <div className="panel-inset compat-panel">
                  <DataValue value={compat} empty="Compatibility report is empty." />
                </div>
                <details className="disclosure compat-disclosure">
                  <summary>Raw compatibility JSON</summary>
                  <div className="compat-json-body">
                    <JsonBlock value={compat} label="Compatibility report" />
                  </div>
                </details>
              </div>
            ) : (
              <div className="compat">
                {statusSummary.length > 0 ? (
                  <div className="compat-summary">
                    {compatSentence ? <p className="compat-summary-text">{compatSentence}</p> : null}
                    <div
                      className="compat-ribbon"
                      role="img"
                      aria-label={`Compatibility status across ${targets.length} target types: ${statusSummary.map((s) => `${statusLabel(s.status)} ${s.count}`).join(', ')}`}
                    >
                      {statusSummary.map((s) => (
                        <span
                          key={s.status}
                          className={`compat-ribbon-seg is-${compatStatusTone(s.status)}`}
                          style={{ flexGrow: s.count }}
                          title={`${statusLabel(s.status)}: ${s.count}`}
                        />
                      ))}
                    </div>
                    <div className="compat-legend">
                      {statusSummary.map((s) => (
                        <Pill key={s.status} tone={compatStatusTone(s.status)} dot>
                          {statusLabel(s.status)} · {fmtNumber(s.count, true)}
                        </Pill>
                      ))}
                    </div>
                  </div>
                ) : null}

                {compatModel.counts.length > 0 ? (
                  <div className="compat-block">
                    <div className="compat-block-head">
                      <h3 className="compat-subhead">Coverage</h3>
                      <span className="compat-block-meta">{fmtNumber(compatModel.counts.length, true)} recorded counts</span>
                    </div>
                    <dl className="compat-metrics">
                      {compatModel.counts.map((c) => (
                        <div className="compat-metric" key={c.key}>
                          <dt title={c.key}>{humanKey(c.key)}</dt>
                          <dd className="mono">{typeof c.value === 'number' ? fmtNumber(c.value, true) : <DataValue value={c.value} />}</dd>
                        </div>
                      ))}
                    </dl>
                  </div>
                ) : null}

                {compatModel.unsupportedTargets.length > 0 || compatModel.unsupportedConditions.length > 0 ? (
                  <div className="compat-unsupported">
                    {compatModel.unsupportedTargets.length > 0 ? (
                      <div className="compat-unsupported-row">
                        <div className="compat-unsupported-head">
                          <Pill tone="warn" dot>
                            Unsupported target types
                          </Pill>
                          <span className="compat-unsupported-count mono">{fmtNumber(compatModel.unsupportedTargets.length, true)} recorded</span>
                        </div>
                        <div className="compat-id-chips">
                          {compatModel.unsupportedTargets.map((t, i) => (
                            <span className="compat-id-chip mono" key={i}>
                              {text(t)}
                            </span>
                          ))}
                        </div>
                      </div>
                    ) : null}
                    {compatModel.unsupportedConditions.length > 0 ? (
                      <div className="compat-unsupported-row">
                        <div className="compat-unsupported-head">
                          <Pill tone="warn" dot>
                            Unsupported condition types
                          </Pill>
                          <span className="compat-unsupported-count mono">{fmtNumber(compatModel.unsupportedConditions.length, true)} recorded</span>
                        </div>
                        <div className="compat-id-chips">
                          {compatModel.unsupportedConditions.map((t, i) => (
                            <span className="compat-id-chip mono" key={i}>
                              {text(t)}
                            </span>
                          ))}
                        </div>
                      </div>
                    ) : null}
                  </div>
                ) : null}

                {targets.length > 0 ? (
                  <div className="compat-block">
                    <div className="compat-block-head">
                      <h3 className="compat-subhead">Server target types</h3>
                      <span className="compat-block-meta mono">{fmtNumber(targets.length, true)} tracked</span>
                    </div>
                    <div className="table-wrap compat-table-wrap">
                      <table className="table table-compact compat-table">
                        <thead>
                          <tr>
                            <th scope="col">Type</th>
                            <th scope="col">Status</th>
                            <th scope="col" className="num">
                              Actions
                            </th>
                            <th scope="col" className="num">
                              Quests
                            </th>
                            <th scope="col" className="col-expand">
                              <span className="sr-only">Detail</span>
                            </th>
                          </tr>
                        </thead>
                        <tbody>
                          {visibleTargets.map((t) => {
                            const key = `target-${t.id}`;
                            const open = expandedTargets.has(key);
                            const hasSamples = t.questIds.length > 0 || t.stepSample.length > 0 || t.paramSample.length > 0 || t.sourceRefs.length > 0 || t.extra.length > 0;
                            return (
                              <Fragment key={key}>
                                <tr className={cx(open && 'is-expanded')}>
                                  <td className="mono compat-type">{t.id}</td>
                                  <td>
                                    {t.status ? (
                                      <Pill tone={compatStatusTone(t.status)} dot>
                                        {statusLabel(t.status)}
                                      </Pill>
                                    ) : (
                                      <span className="dv-empty">Not recorded</span>
                                    )}
                                  </td>
                                  <td className="num mono">{t.actionCount === null ? '—' : fmtNumber(t.actionCount, true)}</td>
                                  <td className="num mono">{t.questCount === null ? '—' : fmtNumber(t.questCount, true)}</td>
                                  <td className="col-expand">
                                    <button
                                      type="button"
                                      className="icon-btn"
                                      onClick={() => toggleTarget(key)}
                                      aria-expanded={open}
                                      aria-label={open ? `Hide target type ${t.id} detail` : `Show target type ${t.id} detail`}
                                      title={open ? 'Hide details' : 'Show details'}
                                    >
                                      <Icon name={open ? 'chevronDown' : 'chevronRight'} size={16} />
                                    </button>
                                  </td>
                                </tr>
                                {open ? (
                                  <tr className="compat-target-detail-row">
                                    <td colSpan={5}>
                                      <div className="compat-target-detail">
                                        {t.implementation || t.evidence || t.verification ? (
                                          <div className="compat-detail-grid">
                                            {t.implementation ? (
                                              <div>
                                                <span className="detail-label">Implementation</span>
                                                <p>{t.implementation}</p>
                                              </div>
                                            ) : null}
                                            {t.evidence ? (
                                              <div>
                                                <span className="detail-label">Evidence</span>
                                                <p>{t.evidence}</p>
                                              </div>
                                            ) : null}
                                            {t.verification ? (
                                              <div>
                                                <span className="detail-label">Verification</span>
                                                <p>{t.verification}</p>
                                              </div>
                                            ) : null}
                                          </div>
                                        ) : (
                                          <p className="muted-text">No implementation, evidence or verification notes are recorded for this target type.</p>
                                        )}
                                        {hasSamples ? (
                                          <details className="disclosure compat-target-more">
                                            <summary>Samples &amp; references</summary>
                                            <div className="compat-more-body">
                                              {t.questIds.length > 0 ? (
                                                <div className="compat-ref">
                                                  <span className="detail-label">Quest IDs · {fmtNumber(t.questIds.length, true)}</span>
                                                  <div className="panel-inset">
                                                    <DataValue value={t.questIds} />
                                                  </div>
                                                </div>
                                              ) : null}
                                              {t.stepSample.length > 0 ? (
                                                <div className="compat-ref">
                                                  <span className="detail-label">Step ID sample</span>
                                                  <div className="panel-inset">
                                                    <DataValue value={t.stepSample} />
                                                  </div>
                                                </div>
                                              ) : null}
                                              {t.paramSample.length > 0 ? (
                                                <div className="compat-ref">
                                                  <span className="detail-label">Parameter sample</span>
                                                  <div className="panel-inset">
                                                    <DataValue value={t.paramSample} />
                                                  </div>
                                                </div>
                                              ) : null}
                                              {t.sourceRefs.length > 0 ? (
                                                <div className="compat-ref">
                                                  <span className="detail-label">Source refs</span>
                                                  <div className="panel-inset">
                                                    <DataValue value={t.sourceRefs} />
                                                  </div>
                                                </div>
                                              ) : null}
                                              {t.extra.map((x) => (
                                                <div className="compat-ref" key={x.key}>
                                                  <span className="detail-label">{humanKey(x.key)}</span>
                                                  <div className="panel-inset">
                                                    <DataValue value={x.value} />
                                                  </div>
                                                </div>
                                              ))}
                                            </div>
                                          </details>
                                        ) : null}
                                      </div>
                                    </td>
                                  </tr>
                                ) : null}
                              </Fragment>
                            );
                          })}
                        </tbody>
                      </table>
                    </div>
                    <div className="compat-table-foot">
                      <span className="compat-table-count">
                        Showing <strong className="mono">{fmtNumber(visibleTargets.length, true)}</strong> of{' '}
                        <strong className="mono">{fmtNumber(targets.length, true)}</strong> target types
                      </span>
                      {targets.length > 8 ? (
                        <button
                          type="button"
                          className="link-btn compat-show-toggle"
                          onClick={() => setShowAllTargets((prev) => !prev)}
                          aria-expanded={showAllTargets}
                        >
                          {showAllTargets ? 'Show fewer' : `Show all ${fmtNumber(targets.length, true)}`}
                          <Icon name={showAllTargets ? 'chevronDown' : 'chevronRight'} size={14} />
                        </button>
                      ) : null}
                    </div>
                  </div>
                ) : null}

                {compatModel.conditions.length > 0 ? (
                  <div className="compat-block">
                    <div className="compat-block-head">
                      <h3 className="compat-subhead">Condition types</h3>
                      <span className="compat-block-meta mono">{fmtNumber(compatModel.conditions.length, true)} tracked</span>
                    </div>
                    <ul className="cond-list">
                      {compatModel.conditions.map((c) => {
                        const hasSamples = c.definitionSample.length > 0 || c.taskSample.length > 0 || c.extra.length > 0;
                        return (
                          <li key={`cond-${c.id}`} className="cond-item">
                            <div className="cond-head">
                              <span className="mono cond-id">Type {c.id}</span>
                              {c.status ? (
                                <Pill tone={compatStatusTone(c.status)} dot>
                                  {statusLabel(c.status)}
                                </Pill>
                              ) : (
                                <Pill tone="muted">Status not recorded</Pill>
                              )}
                              <span className="cond-counts mono">
                                {c.definitionCount !== null ? `${fmtNumber(c.definitionCount, true)} definitions` : null}
                                {c.definitionCount !== null && c.taskCount !== null ? ' · ' : ''}
                                {c.taskCount !== null ? `${fmtNumber(c.taskCount, true)} tasks` : null}
                              </span>
                            </div>
                            {c.implementation ? <p className="cond-impl">{c.implementation}</p> : null}
                            {hasSamples ? (
                              <details className="disclosure cond-more">
                                <summary>Samples &amp; references</summary>
                                <div className="compat-more-body">
                                  {c.definitionSample.length > 0 ? (
                                    <div className="compat-ref">
                                      <span className="detail-label">Definition ID sample · {fmtNumber(c.definitionSample.length, true)}</span>
                                      <div className="panel-inset">
                                        <DataValue value={c.definitionSample} />
                                      </div>
                                    </div>
                                  ) : null}
                                  {c.taskSample.length > 0 ? (
                                    <div className="compat-ref">
                                      <span className="detail-label">Task ID sample · {fmtNumber(c.taskSample.length, true)}</span>
                                      <div className="panel-inset">
                                        <DataValue value={c.taskSample} />
                                      </div>
                                    </div>
                                  ) : null}
                                  {c.extra.map((x) => (
                                    <div className="compat-ref" key={x.key}>
                                      <span className="detail-label">{humanKey(x.key)}</span>
                                      <div className="panel-inset">
                                        <DataValue value={x.value} />
                                      </div>
                                    </div>
                                  ))}
                                </div>
                              </details>
                            ) : null}
                          </li>
                        );
                      })}
                    </ul>
                  </div>
                ) : null}

                {compatModel.integrity.length > 0 ? (
                  <div className="compat-block">
                    <div className="compat-block-head">
                      <h3 className="compat-subhead">Reference integrity</h3>
                      {integrityOk ? (
                        <Pill tone="ok" dot>
                          No missing references reported
                        </Pill>
                      ) : (
                        <Pill tone="danger" dot>
                          Non-zero missing reference counts
                        </Pill>
                      )}
                    </div>
                    <div className="integrity-grid">
                      {compatModel.integrity.map((item) => (
                        <div className="integrity-item" key={item.key}>
                          <span className="integrity-label">{humanKey(item.key)}</span>
                          <Pill tone={item.value === 0 ? 'ok' : 'danger'} mono>
                            {fmtNumber(item.value, true)}
                          </Pill>
                        </div>
                      ))}
                    </div>
                  </div>
                ) : null}

                {compatModel.sections.length > 0 || compatModel.sourcesPresent ? (
                  <details className="disclosure compat-disclosure">
                    <summary>Report details &amp; provenance</summary>
                    <div className="compat-more-body">
                      {compatModel.sourcesPresent ? (
                        <div className="compat-ref">
                          <span className="detail-label">Sources</span>
                          <div className="panel-inset">
                            <DataValue value={compatModel.sources} />
                          </div>
                        </div>
                      ) : null}
                      {compatModel.sections.map((s) => (
                        <div className="compat-ref" key={s.key}>
                          <span className="detail-label">{humanKey(s.key)}</span>
                          <div className="panel-inset">
                            <DataValue value={s.value} />
                          </div>
                        </div>
                      ))}
                    </div>
                  </details>
                ) : null}

                {compatModel.quests ? (
                  <details className="disclosure compat-disclosure">
                    <summary>
                      Per-quest matrix · <span className="mono">{fmtNumber(compatModel.quests.length, true)}</span> quests recorded
                    </summary>
                    <div className="compat-more-body">
                      <div className="panel-inset">
                        <DataValue value={compatModel.quests} />
                      </div>
                    </div>
                  </details>
                ) : null}

                <details className="disclosure compat-disclosure">
                  <summary>Raw compatibility JSON</summary>
                  <div className="compat-json-body">
                    <JsonBlock value={compat} label="Compatibility report" />
                  </div>
                </details>
              </div>
            )}
          </Card>

          {/* Datasets */}
          <Card
            className="fnd-card fnd-card-datasets"
            title="Datasets"
            flush
            actions={
              datasetsMeta.count > 0 ? (
                <div className="pill-row">
                  <Pill tone={datasetsMeta.hashed === datasetsMeta.count ? 'ok' : 'warn'} dot mono>
                    {fmtNumber(datasetsMeta.hashed, true)}/{fmtNumber(datasetsMeta.count, true)} hashed
                  </Pill>
                  <span className="meta-stamp mono">{fmtBytes(datasetsMeta.totalBytes)} listed</span>
                </div>
              ) : undefined
            }
          >
            {summary.datasets.length === 0 ? (
              <div className="pad">
                <EmptyState compact icon="database" title="No datasets reported" hint="The Foundry summary listed no dataset files." />
              </div>
            ) : (
              <>
                <div className="table-wrap">
                  <table className="table table-compact foundry-datasets">
                    <thead>
                      <tr>
                        <th scope="col">Dataset</th>
                        <th scope="col" className="num">
                          Size
                        </th>
                        <th scope="col">SHA-256</th>
                      </tr>
                    </thead>
                    <tbody>
                      {summary.datasets.map((d, i) => (
                        <tr key={`${d.name}-${i}`}>
                          <td className="mono">
                            <span className="foundry-path-cell">
                              <span className="foundry-path" title={d.name}>
                                {d.name || '—'}
                              </span>
                              {d.name ? <CopyButton value={d.name} label={`dataset path ${d.name}`} /> : null}
                            </span>
                          </td>
                          <td className="num mono nowrap">{fmtBytes(d.size_bytes)}</td>
                          <td>
                            {d.sha256 ? (
                              <span className="hash-cell">
                                <span className="mono hash-text foundry-hash" title={d.sha256}>
                                  {shortSha(d.sha256, 20)}
                                </span>
                                <CopyButton value={d.sha256} label={`SHA-256 of ${d.name}`} />
                              </span>
                            ) : (
                              <span className="dv-empty">Not recorded</span>
                            )}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
                <div className="table-note">
                  <Icon name="info" size={14} />
                  Read from the Foundry data directory. Sizes and hashes are reported per listed file; the total is the sum of these files and hashes appear only when the backend returns them.
                </div>
              </>
            )}
          </Card>

          {/* Recordings */}
          <Card
            className="fnd-card fnd-card-recordings"
            title="Recordings"
            flush
            actions={
              <div className="pill-row">
                <span className="meta-stamp mono">
                  {filteredRecordings.length === recordings.length
                    ? countLabel(recordings.length, 'file')
                    : `${fmtNumber(filteredRecordings.length, true)} of ${fmtNumber(recordings.length, true)}`}
                </span>
                {recordings.length > 0 ? <span className="meta-stamp mono">{fmtBytes(recordingsMeta.totalBytes)} listed</span> : null}
              </div>
            }
          >
            {recordings.length === 0 ? (
              <div className="pad">
                <EmptyState compact icon="activity" title="No recordings found" hint="Recorded sessions listed by the Foundry will appear here." />
              </div>
            ) : (
              <>
                <div className="foundry-rec-toolbar">
                  <div className="search-input search-input-sm">
                    <Icon name="search" size={14} />
                    <input
                      className="input input-sm"
                      type="search"
                      placeholder="Filter by name or kind…"
                      value={recQuery}
                      onChange={(e) => setRecQuery(e.target.value)}
                      aria-label="Filter recordings by name or kind"
                      autoComplete="off"
                      spellCheck={false}
                    />
                    {recQuery ? (
                      <button type="button" className="search-clear" onClick={() => setRecQuery('')} aria-label="Clear recording filter">
                        <Icon name="close" size={13} />
                      </button>
                    ) : null}
                  </div>
                  <select
                    className="select select-sm"
                    value={recKind}
                    onChange={(e) => setRecKind(e.target.value)}
                    aria-label="Filter recordings by kind"
                  >
                    <option value="all">All kinds ({fmtNumber(recordings.length, true)})</option>
                    {recordingsMeta.kinds.map(([kind, count]) => (
                      <option key={kind} value={kind}>
                        {kind} ({fmtNumber(count, true)})
                      </option>
                    ))}
                  </select>
                  {recQuery || recKind !== 'all' ? (
                    <button
                      type="button"
                      className="link-btn"
                      onClick={() => {
                        setRecQuery('');
                        setRecKind('all');
                      }}
                    >
                      Clear
                    </button>
                  ) : null}
                </div>
                {filteredRecordings.length === 0 ? (
                  <div className="pad">
                    <EmptyState
                      compact
                      icon="activity"
                      title="No recordings match this filter"
                      hint="Try a broader name search or reset the kind filter."
                      action={
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() => {
                            setRecQuery('');
                            setRecKind('all');
                          }}
                        >
                          Clear filter
                        </button>
                      }
                    />
                  </div>
                ) : (
                  <div className="table-wrap table-scroll-md">
                    <table className="table table-compact foundry-recordings">
                      <thead>
                        <tr>
                          <th scope="col">Name</th>
                          <th scope="col">Kind</th>
                          <th scope="col" className="num">
                            Size
                          </th>
                          <th scope="col">Modified</th>
                        </tr>
                      </thead>
                      <tbody>
                        {filteredRecordings.map((r, i) => (
                          <tr key={`${r.name}-${i}`}>
                            <td className="mono">
                              <span className="foundry-path" title={r.name}>
                                {r.name || '—'}
                              </span>
                            </td>
                            <td>
                              <Pill tone="muted">{r.kind || 'recording'}</Pill>
                            </td>
                            <td className="num mono nowrap">{fmtBytes(r.size_bytes)}</td>
                            <td className="nowrap" title={r.modified_ms ? fmtDateTime(r.modified_ms) : undefined}>
                              {r.modified_ms ? fmtRelative(r.modified_ms) : '—'}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
                <div className="table-note">
                  <Icon name="info" size={14} />
                  Read-only listing of the recordings directory{recordings.length >= 500 ? ' — the backend caps the listing at the 500 most recent files.' : '.'}
                </div>
              </>
            )}
          </Card>
      </div>
    </div>
  );
}

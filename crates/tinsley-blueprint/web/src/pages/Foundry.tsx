import { useMemo, useState } from 'react';
import { api, downloadPostJson, toApiError } from '../api';
import { useAsync } from '../hooks';
import { normalizeFoundrySummary, pickBlockers, pickRecordings } from '../normalize';
import type { FoundryBlocker, FoundryRecording, FoundrySummary } from '../types';
import { cx, fileStamp, fmtBytes, fmtDateTime, fmtNumber, fmtRelative, shortSha } from '../format';
import { useCapability } from '../session';
import { Icon } from '../components/Icons';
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
  Skeleton,
  SkeletonRows,
} from '../components/ui';

interface FoundryData {
  summary: FoundrySummary;
  blockers: FoundryBlocker[];
  recordings: FoundryRecording[];
}

function severityTone(severity: string): 'ok' | 'warn' | 'danger' | 'muted' | 'info' {
  const s = severity.toLowerCase();
  if (/block|crit|high|fail|broken|open/.test(s)) return 'danger';
  if (/warn|medium|partial|evid|pending|progress/.test(s)) return 'warn';
  if (/resolved|closed|fixed|done|low|info|note/.test(s)) return 'muted';
  return 'muted';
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
    return {
      summary,
      blockers: pickBlockers(blockersRaw, summary.blockers),
      recordings: pickRecordings(recordingsRaw, summary.recordings),
    };
  }, []);
  const [exporting, setExporting] = useState(false);

  const data = state.data;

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

  const blockerCounts = useMemo(() => {
    const map = new Map<string, number>();
    for (const b of data?.blockers ?? []) {
      const key = b.severity.trim() || 'Unspecified';
      map.set(key, (map.get(key) ?? 0) + 1);
    }
    return Array.from(map.entries());
  }, [data]);

  const header = (
    <PageHeader
      eyebrow="Operations"
      title="Foundry"
      description="Build inputs, dataset integrity, compatibility evidence, recordings and documentation assembled for diagnostics."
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
      <>
        {header}
        <div className="foundry-strip">
          {Array.from({ length: 5 }, (_, i) => (
            <div className="foundry-cell" key={i}>
              <Skeleton className="sk-w-40" />
              <Skeleton className="sk-w-60 sk-h-14 sk-mt-sm" />
            </div>
          ))}
        </div>
        <div className="grid grid-foundry">
          <div className="col-span-2 stack">
            <div className="card">
              <SkeletonRows rows={6} />
            </div>
            <div className="card">
              <SkeletonRows rows={4} />
            </div>
          </div>
          <div className="stack">
            <div className="card">
              <SkeletonRows rows={4} />
            </div>
          </div>
        </div>
      </>
    );
  }

  if (!data) {
    return (
      <>
        {header}
        <ErrorState error={state.error} onRetry={() => state.reload(false)} title="Could not load Foundry summary" />
      </>
    );
  }

  const { summary, blockers, recordings } = data;

  return (
    <>
      {header}

      <CapabilityNotice id="foundry" />

      {state.error ? (
        <InlineAlert tone="warn" compact>
          Refresh failed — showing the last successful snapshot: {state.error.message}
        </InlineAlert>
      ) : null}

      <div className="foundry-strip">
        <div className="foundry-cell">
          <span className="mini-label">Commit</span>
          <span className="foundry-value mono">
            {summary.commit ? (
              <>
                <span title={summary.commit}>{shortSha(summary.commit, 14)}</span>
                <CopyButton value={summary.commit} label="commit" />
              </>
            ) : (
              '—'
            )}
          </span>
        </div>
        <div className="foundry-cell">
          <span className="mini-label">Branch</span>
          <span className="foundry-value mono">{summary.branch || '—'}</span>
        </div>
        <div className="foundry-cell">
          <span className="mini-label">Datasets</span>
          <span className="foundry-value mono">{fmtNumber(summary.datasets.length, true)}</span>
        </div>
        <div className="foundry-cell">
          <span className="mini-label">Recordings</span>
          <span className="foundry-value mono">{fmtNumber(recordings.length, true)}</span>
        </div>
        <div className="foundry-cell">
          <span className="mini-label">Evidence blockers</span>
          <span className={cx('foundry-value mono', blockers.length > 0 && 'tone-warn-text')}>{fmtNumber(blockers.length, true)}</span>
        </div>
        <div className="foundry-cell">
          <span className="mini-label">Docs</span>
          <span className="foundry-value mono">{fmtNumber(summary.docs.length, true)}</span>
        </div>
      </div>

      <div className="grid grid-foundry">
        <div className="col-span-2 stack">
          <Card
            eyebrow="Evidence"
            title="Evidence blockers"
            flush
            actions={
              <div className="pill-row">
                {blockerCounts.slice(0, 4).map(([sev, count]) => (
                  <Pill key={sev} tone={severityTone(sev === 'Unspecified' ? '' : sev)} mono>
                    {sev}: {count}
                  </Pill>
                ))}
              </div>
            }
          >
            {blockers.length === 0 ? (
              <div className="pad">
                <InlineAlert tone="ok" compact icon="check">
                  No evidence blockers are reported in the blocker registry.
                </InlineAlert>
              </div>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact table-hover blockers-table">
                  <thead>
                    <tr>
                      <th scope="col">Severity</th>
                      <th scope="col">System</th>
                      <th scope="col">Affected</th>
                      <th scope="col">Note</th>
                    </tr>
                  </thead>
                  <tbody>
                    {blockers.map((b, i) => (
                      <tr key={i}>
                        <td>
                          {b.severity ? (
                            <Pill tone={severityTone(b.severity)} dot>
                              {b.severity}
                            </Pill>
                          ) : (
                            <Pill tone="muted">—</Pill>
                          )}
                        </td>
                        <td className="mono small">{b.system || '—'}</td>
                        <td>{b.affected || '—'}</td>
                        <td>{b.note || '—'}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            <div className="table-note">
              <Icon name="info" size={14} />
              Parsed from the evidence blocker registry. Rows are shown as recorded — Blueprint does not reinterpret severity or scope.
            </div>
          </Card>

          <Card eyebrow="Inputs" title="Datasets" flush>
            {summary.datasets.length === 0 ? (
              <div className="pad">
                <EmptyState compact icon="database" title="No datasets reported" hint="The Foundry summary listed no dataset files." />
              </div>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Dataset</th>
                      <th scope="col" className="num">Size</th>
                      <th scope="col">SHA-256</th>
                    </tr>
                  </thead>
                  <tbody>
                    {summary.datasets.map((d, i) => (
                      <tr key={`${d.name}-${i}`}>
                        <td className="mono break-all">{d.name || '—'}</td>
                        <td className="num mono nowrap">{fmtBytes(d.size_bytes)}</td>
                        <td>
                          {d.sha256 ? (
                            <span className="hash-cell">
                              <span className="mono hash-text" title={d.sha256}>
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
            )}
          </Card>

          <Card eyebrow="Capture library" title="Recordings" flush actions={<span className="meta-stamp">{fmtNumber(recordings.length, true)} files</span>}>
            {recordings.length === 0 ? (
              <div className="pad">
                <EmptyState compact icon="activity" title="No recordings found" hint="Recorded sessions listed by the Foundry will appear here." />
              </div>
            ) : (
              <div className="table-wrap table-scroll-md">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Name</th>
                      <th scope="col">Kind</th>
                      <th scope="col" className="num">Size</th>
                      <th scope="col">Modified</th>
                    </tr>
                  </thead>
                  <tbody>
                    {recordings.map((r, i) => (
                      <tr key={`${r.name}-${i}`}>
                        <td className="mono break-all">{r.name || '—'}</td>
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
          </Card>
        </div>

        <div className="stack">
          <Card eyebrow="Compatibility" title="Compatibility report">
            {summary.compat === null || summary.compat === undefined || summary.compat === '' ? (
              <EmptyState compact icon="layers" title="No compatibility report" hint="The Foundry did not return a compatibility summary. Nothing is inferred in its place." />
            ) : (
              <div className="panel-inset compat-panel">
                <DataValue value={summary.compat} empty="Compatibility report is empty." />
              </div>
            )}
          </Card>

          <Card eyebrow="Reference" title="Documentation" actions={<span className="meta-stamp">{fmtNumber(summary.docs.length, true)} files</span>}>
            {summary.docs.length === 0 ? (
              <p className="muted-text">No documentation files are listed by the Foundry.</p>
            ) : (
              <ul className="doc-list">
                {summary.docs.map((doc, i) => (
                  <li key={`${doc}-${i}`}>
                    <span className="doc-icon" aria-hidden="true">
                      <Icon name="file" size={14} />
                    </span>
                    <span className="mono break-all">{doc}</span>
                  </li>
                ))}
              </ul>
            )}
          </Card>

          <Card eyebrow="Diagnostics" title="Diagnostic bundle">
            <div className="stack-sm">
              <p className="muted-text">
                Builds a single JSON bundle for support and troubleshooting. It includes the overview, capabilities, service posture, recent audit entries, a bounded
                and redacted log tail, dataset metadata and evidence blockers.
              </p>
              <InlineAlert tone="info" compact icon="shield">
                Raw secrets and save files are never included in the bundle.
              </InlineAlert>
              <button type="button" className="btn btn-primary" onClick={() => void exportBundle()} disabled={exporting}>
                {exporting ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="download" size={15} />}
                {exporting ? 'Building bundle…' : 'Export diagnostic bundle'}
              </button>
              <p className="fine-print">
                Delivered as <code className="mono">blueprint-diagnostic-bundle-&lt;timestamp&gt;.json</code> via <code className="mono">POST /api/foundry/diagnostic-bundle</code>.
              </p>
            </div>
          </Card>

          <Card eyebrow="Notes" title="Reading the Foundry">
            <ul className="note-list">
              <li>Datasets are listed from the Foundry summary with their recorded sizes; hashes are shown only when the backend reports them.</li>
              <li>Compatibility content is rendered exactly as returned, including nested lists and objects.</li>
              <li>Recordings and docs are read-only listings — nothing here modifies files on disk.</li>
            </ul>
          </Card>
        </div>
      </div>
    </>
  );
}

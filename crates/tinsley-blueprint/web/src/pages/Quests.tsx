import { useEffect, useState } from 'react';
import { api, downloadFromApi, toApiError } from '../api';
import { copyText, useAccounts, useAsync } from '../hooks';
import { normalizeQuestInspect } from '../normalize';
import type { QuestInspect } from '../types';
import { navigate } from '../router';
import type { Route } from '../router';
import { cx, fileStamp, fmtDateTime, fmtNumber, fmtRelative, heuristicTone, text, titleCase } from '../format';
import type { Tone } from '../format';
import { Icon } from '../components/Icons';
import type { IconName } from '../components/Icons';
import { AccountPicker } from '../components/AccountPicker';
import { DataValue } from '../components/DataValue';
import { useToast } from '../components/Toast';
import { useCapability } from '../session';
import {
  CapabilityNotice,
  Card,
  EmptyState,
  ErrorState,
  InlineAlert,
  PageHeader,
  Pill,
  SkeletonRows,
  SubHead,
} from '../components/ui';

interface StatusMeta {
  label: string;
  tone: Tone;
  icon: IconName;
}

const STATUS_ORDER = ['verified', 'failed', 'unsupported', 'unknown', 'missing_evidence'] as const;

const STATUS_META: Record<string, StatusMeta> = {
  verified: { label: 'Verified', tone: 'ok', icon: 'check' },
  failed: { label: 'Failed', tone: 'danger', icon: 'close' },
  unsupported: { label: 'Unsupported', tone: 'warn', icon: 'ban' },
  unknown: { label: 'Unknown', tone: 'muted', icon: 'help' },
  missing_evidence: { label: 'Missing evidence', tone: 'violet', icon: 'file' },
};

function statusMeta(status: string): StatusMeta {
  return (
    STATUS_META[status] ?? {
      label: titleCase(status || 'unknown'),
      tone: heuristicTone(status),
      icon: 'help',
    }
  );
}

export function QuestsPage({ route }: { route: Route }) {
  const toast = useToast();
  const { feature: questFeature, blocked: questBlocked } = useCapability('quest_inspector');
  const accountsState = useAccounts();
  const queryAccount = route.query.account ?? '';
  const [account, setAccount] = useState(queryAccount);
  const [exporting, setExporting] = useState(false);

  useEffect(() => {
    setAccount(queryAccount);
  }, [queryAccount]);

  const state = useAsync<QuestInspect | null>(
    (signal) => {
      if (!account || questBlocked) return Promise.resolve(null);
      return api<unknown>(`/api/quests/inspect?account=${encodeURIComponent(account)}`, { signal }).then(normalizeQuestInspect);
    },
    [account, questBlocked],
  );
  const data = account ? state.data : null;

  const chooseAccount = (next: string[]) => {
    const acc = (next[0] ?? '').trim();
    setAccount(acc);
    navigate(acc ? `quests?account=${encodeURIComponent(acc)}` : 'quests', { replace: true });
  };

  const exportJson = async () => {
    if (!account || exporting) return;
    setExporting(true);
    try {
      await downloadFromApi(`/api/quests/export?account=${encodeURIComponent(account)}`, `blueprint-quest-${account}-${fileStamp()}.json`);
      toast.push(`Quest inspector JSON for ${account} was downloaded.`, 'ok', 'Export ready');
    } catch (err) {
      toast.push(toApiError(err).message, 'danger', 'Export failed');
    } finally {
      setExporting(false);
    }
  };

  const copyJson = async () => {
    if (!data) return;
    const ok = await copyText(JSON.stringify(data, null, 2));
    toast.push(ok ? 'Inspector JSON copied to the clipboard.' : 'The clipboard is not available in this browser context.', ok ? 'ok' : 'warn');
  };

  const header = (
    <PageHeader
      eyebrow="World"
      title="Quest Inspector"
      description="Read-only diagnostics for an account's current task, step and action. Conditions are reported with their verification status — nothing here changes the save."
      meta={
        data ? (
          <>
            <span className="meta-stamp">Inspected {fmtDateTime(data.exported_at_ms)}</span>
            <span className="meta-stamp">({fmtRelative(data.exported_at_ms)})</span>
          </>
        ) : null
      }
      actions={
        <>
          <button type="button" className="btn btn-sm" onClick={() => void copyJson()} disabled={!data}>
            <Icon name="copy" size={14} />
            Copy JSON
          </button>
          <button type="button" className="btn btn-sm btn-primary" onClick={() => void exportJson()} disabled={!account || !data || exporting || questBlocked}>
            {exporting ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="download" size={15} />}
            {exporting ? 'Exporting…' : 'Export JSON'}
          </button>
        </>
      }
    />
  );

  return (
    <>
      {header}
      <CapabilityNotice id="quest_inspector" />

      {questBlocked ? (
        <InlineAlert tone="warn" icon="ban" compact title="Quest inspector is unavailable in this build">
          {questFeature?.note || 'The backend reports the quest inspector capability as unavailable.'}
        </InlineAlert>
      ) : null}

      <Card eyebrow="Target" title="Account" actions={account ? <button type="button" className="btn btn-sm btn-ghost" onClick={() => chooseAccount([])}>Clear selection</button> : null}>
        <div className="quest-picker-wrap">
          <AccountPicker
            accounts={accountsState.accounts}
            loading={accountsState.loading}
            error={accountsState.error}
            onRetry={accountsState.reload}
            selected={account ? [account] : []}
            onChange={chooseAccount}
            multiple={false}
            placeholder="Search for an account to inspect…"
            ariaLabel="Search accounts to inspect"
          />
          <p className="fine-print">
            Inspector data comes from <code className="mono">GET /api/quests/inspect?account=…</code>. Export uses{' '}
            <code className="mono">GET /api/quests/export?account=…</code> and downloads the same JSON as a file.
          </p>
        </div>
      </Card>

      {questBlocked ? null : !account ? (
        <div className="card">
          <EmptyState
            icon="map"
            title="Choose an account to inspect"
            hint="Pick an account above to read its current task, step, action, condition checks, blockers and dependencies."
          />
        </div>
      ) : state.loading && !state.data ? (
        <div className="card">
          <SkeletonRows rows={8} />
        </div>
      ) : state.error && !state.data ? (
        state.error.status === 404 ? (
          <div className="card">
            <EmptyState
              icon="map"
              title={`No quest state found for “${account}”`}
              hint={state.error.message || 'The save may not exist, or it has no inspectable quest state.'}
              action={
                <button type="button" className="btn btn-sm" onClick={() => state.reload(false)}>
                  Try again
                </button>
              }
            />
          </div>
        ) : (
          <ErrorState error={state.error} onRetry={() => state.reload(false)} title={`Could not inspect ${account}`} />
        )
      ) : data ? (
        <QuestView data={data} />
      ) : null}
    </>
  );
}

function QuestView({ data }: { data: QuestInspect }) {
  const main = data.main_task;
  const stepIdx = main ? main.step_idx ?? main.step_index ?? null : null;
  const counts = new Map<string, number>();
  for (const status of STATUS_ORDER) counts.set(status, 0);
  for (const c of data.conditions) counts.set(c.status, (counts.get(c.status) ?? 0) + 1);
  const otherStatuses = Array.from(counts.keys()).filter((s) => !(STATUS_ORDER as readonly string[]).includes(s) && (counts.get(s) ?? 0) > 0);
  const legendKeys = [...STATUS_ORDER, ...otherStatuses];

  return (
    <div className="stack">
      {/* Summary */}
      <div className="quest-hero">
        <div className="quest-hero-main">
          <div className="eyebrow">Current task</div>
          {main ? (
            <>
              <h2 className="quest-hero-title">{main.name || `Task #${text(main.task_id)}`}</h2>
              <div className="quest-hero-meta">
                <span className="meta-chip">
                  Task <span className="mono">#{text(main.task_id)}</span>
                </span>
                <span className="meta-chip">
                  Step <span className="mono">{main.step_id !== null ? `#${text(main.step_id)}` : '—'}</span>
                </span>
                <span className="meta-chip">
                  Step index <span className="mono">{stepIdx !== null ? fmtNumber(stepIdx, true) : '—'}</span>
                  {main.total_steps !== null ? (
                    <>
                      {' '}
                      of <span className="mono">{fmtNumber(main.total_steps, true)}</span>
                    </>
                  ) : null}
                </span>
                <span className="meta-chip">
                  Map <span className="mono">{data.map_id !== null ? text(data.map_id) : '—'}</span>
                </span>
              </div>
            </>
          ) : (
            <div className="quest-hero-empty">
              <p className="muted-text">No active main task is recorded for this account.</p>
              <div className="quest-hero-meta">
                <span className="meta-chip">
                  Map <span className="mono">{data.map_id !== null ? text(data.map_id) : '—'}</span>
                </span>
              </div>
            </div>
          )}
        </div>
        <div className="quest-hero-side">
          <div className="quest-hero-stat">
            <span className="mini-label">Conditions</span>
            <span className="quest-hero-num">{fmtNumber(data.conditions.length, true)}</span>
          </div>
          <div className="quest-hero-stat">
            <span className="mini-label">Blockers</span>
            <span className={cx('quest-hero-num', data.blockers.length > 0 && 'tone-danger-text')}>{fmtNumber(data.blockers.length, true)}</span>
          </div>
          <div className="quest-hero-stat">
            <span className="mini-label">Actions</span>
            <span className="quest-hero-num">{fmtNumber(data.actions.length, true)}</span>
          </div>
        </div>
      </div>

      <div className="grid grid-quests">
        <div className="col-span-2 stack">
          <Card eyebrow="Evidence" title="Condition status" actions={<span className="meta-stamp">{fmtNumber(data.conditions.length, true)} checks</span>}>
            <div className="legend" aria-label="Condition status legend">
              {legendKeys.map((status) => {
                const meta = statusMeta(status);
                const count = counts.get(status) ?? 0;
                return (
                  <span className={cx('legend-item', count === 0 && 'is-zero')} key={status}>
                    <Pill tone={meta.tone} icon={meta.icon}>
                      {meta.label}
                    </Pill>
                    <span className="legend-count mono">{fmtNumber(count, true)}</span>
                  </span>
                );
              })}
            </div>

            {data.conditions.length === 0 ? (
              <EmptyState compact icon="help" title="No conditions reported" hint="The inspector returned no condition checks for this step." />
            ) : (
              <ul className="cond-list">
                {data.conditions.map((c, i) => {
                  const meta = statusMeta(c.status);
                  return (
                    <li className={cx('cond-row', `cond-tone-${meta.tone}`)} key={`${c.kind}-${i}`}>
                      <div className="cond-status">
                        <Pill tone={meta.tone} icon={meta.icon}>
                          {meta.label}
                        </Pill>
                      </div>
                      <div className="cond-main">
                        <div className="cond-kind mono">{c.kind}</div>
                        <div className="cond-detail">
                          <DataValue value={c.detail} empty="No detail provided" />
                        </div>
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </Card>

          <Card eyebrow="Actions" title="Action list" flush>
            {data.actions.length === 0 ? (
              <div className="pad">
                <EmptyState compact icon="list" title="No actions listed" hint="The inspector returned no action entries for this step." />
              </div>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Action</th>
                      <th scope="col">Target type</th>
                      <th scope="col">Necessary</th>
                      <th scope="col">Status</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.actions.map((a, i) => (
                      <tr key={`${text(a.action_id)}-${i}`}>
                        <td className="mono">#{text(a.action_id)}</td>
                        <td className="mono">{a.target_type !== null ? text(a.target_type) : '—'}</td>
                        <td>
                          <Pill tone={a.necessary ? 'gold' : 'muted'}>{a.necessary ? 'Necessary' : 'Optional'}</Pill>
                        </td>
                        <td>
                          <Pill tone={heuristicTone(a.status)}>{titleCase(a.status || 'unknown')}</Pill>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>

          <Card eyebrow="Diagnostics" title="Blockers" actions={<Pill tone={data.blockers.length > 0 ? 'danger' : 'ok'} dot>{data.blockers.length > 0 ? `${data.blockers.length} blocking` : 'None'}</Pill>}>
            {data.blockers.length === 0 ? (
              <InlineAlert tone="ok" compact icon="check">
                No blockers are reported for the current step.
              </InlineAlert>
            ) : (
              <ul className="blocker-list">
                {data.blockers.map((b, i) => (
                  <li key={i}>
                    <Icon name="alertTriangle" size={15} />
                    <span>{b}</span>
                  </li>
                ))}
              </ul>
            )}
          </Card>
        </div>

        <div className="stack">
          <Card eyebrow="Current step" title="Active action">
            {!data.action ? (
              <EmptyState compact icon="package" title="No action recorded" hint="The inspector did not report an action for this step." />
            ) : (
              <dl className="kv">
                <div className="kv-row">
                  <dt>Action ID</dt>
                  <dd className="mono">{data.action.action_id !== null ? text(data.action.action_id) : '—'}</dd>
                </div>
                <div className="kv-row">
                  <dt>Target type</dt>
                  <dd className="mono">{data.action.target_type !== null ? text(data.action.target_type) : '—'}</dd>
                </div>
                <div className="kv-row">
                  <dt>Server target type</dt>
                  <dd className="mono">{data.action.server_target_type !== null ? text(data.action.server_target_type) : '—'}</dd>
                </div>
                <div className="kv-row">
                  <dt>Params</dt>
                  <dd>
                    <DataValue value={data.action.params} empty="No params" />
                  </dd>
                </div>
              </dl>
            )}
          </Card>

          <Card eyebrow="Graph" title="Dependencies">
            <div className="panel-inset">
              <DataValue value={data.dependencies} empty="No dependencies recorded" />
            </div>
          </Card>

          <Card eyebrow="Context" title="Map & temp team">
            <dl className="kv">
              <div className="kv-row">
                <dt>Map ID</dt>
                <dd className="mono">{data.map_id !== null ? text(data.map_id) : '—'}</dd>
              </div>
              <div className="kv-row">
                <dt>Temp team</dt>
                <dd>
                  <DataValue value={data.temp_team} empty="No temporary team" />
                </dd>
              </div>
            </dl>
          </Card>

          <Card eyebrow="Reference" title="Status legend">
            <ul className="legend-list">
              <li>
                <Pill tone="ok" icon="check">Verified</Pill> <span>Condition confirmed against recorded evidence.</span>
              </li>
              <li>
                <Pill tone="danger" icon="close">Failed</Pill> <span>Condition was evaluated and did not hold.</span>
              </li>
              <li>
                <Pill tone="warn" icon="ban">Unsupported</Pill> <span>Predicate kind the server cannot evaluate yet.</span>
              </li>
              <li>
                <Pill tone="violet" icon="file">Missing evidence</Pill> <span>Required evidence was not present in the save or recording.</span>
              </li>
              <li>
                <Pill tone="muted" icon="help">Unknown</Pill> <span>No verdict could be derived from the available data.</span>
              </li>
            </ul>
            <SubHead title="Read-only" hint="The inspector never mutates quest state. Use Sparrow Post for reward delivery." />
          </Card>
        </div>
      </div>
    </div>
  );
}

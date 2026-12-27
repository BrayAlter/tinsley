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
} from '../components/ui';

interface StatusMeta {
  label: string;
  tone: Tone;
  icon: IconName;
  meaning: string;
}

const STATUS_ORDER = ['verified', 'failed', 'unsupported', 'unknown', 'missing_evidence'] as const;

const STATUS_META: Record<string, StatusMeta> = {
  verified: { label: 'Verified', tone: 'ok', icon: 'check', meaning: 'Condition confirmed against recorded evidence.' },
  failed: { label: 'Failed', tone: 'danger', icon: 'close', meaning: 'Condition was evaluated and did not hold.' },
  unsupported: { label: 'Unsupported', tone: 'warn', icon: 'ban', meaning: 'Predicate the server cannot evaluate yet.' },
  unknown: { label: 'Unknown', tone: 'muted', icon: 'help', meaning: 'No verdict could be derived from the available data.' },
  missing_evidence: { label: 'Evidence missing', tone: 'violet', icon: 'file', meaning: 'Required evidence was not present in the save or recording.' },
};

function statusMeta(status: string): StatusMeta {
  return (
    STATUS_META[status] ?? {
      label: titleCase(status || 'unknown'),
      tone: heuristicTone(status),
      icon: 'help',
      meaning: 'Status reported by the inspector.',
    }
  );
}

function kindLabel(kind: string): string {
  if (kind.startsWith('action:')) return `Action #${kind.slice('action:'.length)}`;
  if (kind.startsWith('step:')) return `Step ${kind.slice('step:'.length)}`;
  if (kind === 'player_task_state') return 'Player task state';
  if (kind === 'step_resolution') return 'Step resolution';
  return titleCase(kind.replace(/[_:]+/g, ' '));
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
      eyebrow={null}
      title="Quest Inspector"
      description="Read-only view of an account's active task, step and action, with each condition's verification status and any blockers."
      meta={
        data ? (
          <>
            <span className="meta-stamp">Inspected {fmtDateTime(data.exported_at_ms)}</span>
            <span className="meta-stamp">{fmtRelative(data.exported_at_ms)}</span>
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
    <div className="quests-page">
      {header}
      <CapabilityNotice id="quest_inspector" />

      {questBlocked ? (
        <InlineAlert tone="warn" icon="ban" compact title="Quest inspector is unavailable in this build">
          {questFeature?.note || 'The backend reports the quest inspector capability as unavailable.'}
        </InlineAlert>
      ) : null}

      <section className="quest-target" aria-label="Account selection">
        <div className="quest-target-copy">
          <h2 className="quest-target-title">Account</h2>
          <p className="quest-target-sub">Read-only inspection</p>
        </div>
        <div className="quest-picker-wrap">
          <AccountPicker
            accounts={accountsState.accounts}
            loading={accountsState.loading}
            error={accountsState.error}
            onRetry={accountsState.reload}
            selected={account ? [account] : []}
            onChange={chooseAccount}
            multiple={false}
            id="quest-account-search"
            placeholder="Search for an account to inspect…"
            ariaLabel="Search accounts to inspect"
          />
        </div>
        {account ? (
          <button type="button" className="btn btn-sm btn-ghost quest-clear" onClick={() => chooseAccount([])}>
            Clear selection
          </button>
        ) : null}
      </section>

      {questBlocked ? null : !account ? (
        <div className="card quest-empty-card">
          <EmptyState
            icon="map"
            title="Choose an account to inspect"
            hint="Pick an account above to read its current task, step, action, condition checks and blockers."
          />
        </div>
      ) : state.loading && !state.data ? (
        <div className="card quest-empty-card">
          <SkeletonRows rows={8} />
        </div>
      ) : state.error && !state.data ? (
        state.error.status === 404 ? (
          <div className="card quest-empty-card">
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
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Progression stepper                                                 */
/* ------------------------------------------------------------------ */

function QuestStepper({ stepIdx, totalSteps }: { stepIdx: number | null; totalSteps: number | null }) {
  if (totalSteps === null || totalSteps <= 0) {
    return <p className="quest-step-note">The inspector did not report a step count for this task.</p>;
  }
  const inRange = stepIdx !== null && stepIdx >= 0 && stepIdx < totalSteps;
  const current = inRange ? (stepIdx as number) : -1;

  if (totalSteps > 14) {
    const pct = current >= 0 && totalSteps > 1 ? (current / (totalSteps - 1)) * 100 : 0;
    return (
      <div className="quest-track">
        <div className="quest-track-bar" role="img" aria-label={current >= 0 ? `Step ${current + 1} of ${totalSteps}` : `Step position not reported; ${totalSteps} steps`}>
          <span className="quest-track-fill" style={{ width: `${pct}%` }} />
          {current >= 0 ? <span className="quest-track-dot" style={{ left: `${pct}%` }} /> : null}
        </div>
        <span className="quest-track-text">
          Step <strong className="mono">{current >= 0 ? fmtNumber(current + 1, true) : '—'}</strong> of <span className="mono">{fmtNumber(totalSteps, true)}</span>
        </span>
      </div>
    );
  }

  return (
    <ol className="quest-steps" aria-label="Task step progression">
      {Array.from({ length: totalSteps }, (_, i) => {
        const state = current < 0 ? 'unknown' : i < current ? 'done' : i === current ? 'current' : 'upcoming';
        return (
          <li key={i} className={cx('quest-step', `is-${state}`)} aria-current={state === 'current' ? 'step' : undefined}>
            <span className="quest-step-node" aria-hidden="true">
              {state === 'done' ? <Icon name="check" size={11} strokeWidth={2.4} /> : fmtNumber(i + 1, true)}
            </span>
            <span className="quest-step-text">
              <span className="quest-step-label">Step {i + 1}</span>
              {state === 'current' ? <span className="quest-step-tag">Current</span> : state === 'done' ? <span className="quest-step-tag is-done">Passed</span> : null}
            </span>
          </li>
        );
      })}
    </ol>
  );
}

/* ------------------------------------------------------------------ */
/* Quest view                                                          */
/* ------------------------------------------------------------------ */

function QuestView({ data }: { data: QuestInspect }) {
  const main = data.main_task;
  const stepIdx = main ? main.step_idx ?? main.step_index ?? null : null;
  const totalSteps = main ? main.total_steps : null;
  const stepNumber = stepIdx !== null && totalSteps !== null && totalSteps > 0 && stepIdx < totalSteps ? stepIdx + 1 : null;

  const counts = new Map<string, number>();
  for (const status of STATUS_ORDER) counts.set(status, 0);
  for (const c of data.conditions) counts.set(c.status, (counts.get(c.status) ?? 0) + 1);
  const otherStatuses = Array.from(counts.keys()).filter((s) => !(STATUS_ORDER as readonly string[]).includes(s) && (counts.get(s) ?? 0) > 0);
  const legendKeys = [...STATUS_ORDER, ...otherStatuses];
  const verifiedCount = counts.get('verified') ?? 0;

  return (
    <div className="quest-view">
      {/* Progression */}
      <section className="quest-hero" aria-label="Quest progression">
        <div className="quest-hero-top">
          <div className="quest-hero-main">
            <span className="quest-hero-label">Current task</span>
            {main ? (
              <h2 className="quest-hero-title">{main.name || `Task #${text(main.task_id)}`}</h2>
            ) : (
              <h2 className="quest-hero-title is-empty">No active main task</h2>
            )}
            <div className="quest-hero-meta">
              {main ? (
                <>
                  <span className="quest-fact">
                    <span className="quest-fact-k">Task</span>
                    <span className="mono">#{text(main.task_id)}</span>
                  </span>
                  <span className="quest-fact">
                    <span className="quest-fact-k">Step</span>
                    <span className="mono">{stepNumber !== null ? `${fmtNumber(stepNumber, true)} / ${fmtNumber(totalSteps ?? 0, true)}` : '—'}</span>
                  </span>
                  <span className="quest-fact">
                    <span className="quest-fact-k">Step ID</span>
                    <span className="mono">{main.step_id !== null ? text(main.step_id) : '—'}</span>
                  </span>
                </>
              ) : null}
            </div>
            {!main ? <p className="quest-hero-note">No active main task is recorded for this account. The checks below still reflect recorded evidence.</p> : null}
          </div>

          <div className="quest-hero-stats">
            <div className="quest-stat">
              <span className="mini-label">Conditions</span>
              <span className="quest-stat-num">{fmtNumber(data.conditions.length, true)}</span>
            </div>
            <div className="quest-stat">
              <span className="mini-label">Verified</span>
              <span className="quest-stat-num">{fmtNumber(verifiedCount, true)}</span>
            </div>
            <div className="quest-stat">
              <span className="mini-label">Blockers</span>
              <span className={cx('quest-stat-num', data.blockers.length > 0 && 'is-alert')}>{fmtNumber(data.blockers.length, true)}</span>
            </div>
            <div className="quest-stat">
              <span className="mini-label">Actions</span>
              <span className="quest-stat-num">{fmtNumber(data.actions.length, true)}</span>
            </div>
          </div>
        </div>

        {main ? (
          <div className="quest-hero-progress">
            <div className="quest-progress-head">
              <span className="mini-label">Progression</span>
              {stepIdx !== null && totalSteps !== null && totalSteps > 0 && stepIdx >= totalSteps ? (
                <span className="quest-step-note is-warn">Recorded step index {stepIdx} is outside the {totalSteps}-step task definition.</span>
              ) : null}
            </div>
            <QuestStepper stepIdx={stepIdx} totalSteps={totalSteps} />
          </div>
        ) : null}
      </section>

      <div className="quest-grid">
        {/* Main column */}
        <div className="quest-col-main">
          <Card
            title="Condition checks"
            actions={<span className="meta-stamp">{fmtNumber(data.conditions.length, true)} check{data.conditions.length === 1 ? '' : 's'}</span>}
          >
            <div className="quest-legend" aria-label="Condition status counts">
              {legendKeys.map((status) => {
                const meta = statusMeta(status);
                const count = counts.get(status) ?? 0;
                return (
                  <span className={cx('quest-legend-item', count === 0 && 'is-zero')} key={status}>
                    <Pill tone={meta.tone} icon={meta.icon}>
                      {meta.label}
                    </Pill>
                    <span className="quest-legend-count mono">{fmtNumber(count, true)}</span>
                  </span>
                );
              })}
            </div>

            {data.conditions.length === 0 ? (
              <EmptyState compact icon="help" title="No conditions reported" hint="The inspector returned no condition checks for this step." />
            ) : (
              <ul className="quest-cond-list">
                {data.conditions.map((c, i) => {
                  const meta = statusMeta(c.status);
                  return (
                    <li className={cx('quest-cond', `is-${meta.tone}`)} key={`${c.kind}-${i}`}>
                      <span className="quest-cond-mark" aria-hidden="true">
                        <Icon name={meta.icon} size={14} strokeWidth={2.2} />
                      </span>
                      <div className="quest-cond-main">
                        <div className="quest-cond-top">
                          <span className="quest-cond-kind" title={c.kind}>
                            {kindLabel(c.kind)}
                          </span>
                          <Pill tone={meta.tone} icon={meta.icon}>
                            {meta.label}
                          </Pill>
                        </div>
                        <div className="quest-cond-detail">
                          <DataValue value={c.detail} empty="No detail provided" />
                        </div>
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </Card>

          <Card title="Actions" flush>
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
                    {data.actions.map((a, i) => {
                      const meta = statusMeta(a.status);
                      return (
                        <tr key={`${text(a.action_id)}-${i}`}>
                          <td className="mono">#{text(a.action_id)}</td>
                          <td className="mono">{a.target_type !== null ? text(a.target_type) : '—'}</td>
                          <td>
                            <Pill tone={a.necessary ? 'gold' : 'muted'}>{a.necessary ? 'Necessary' : 'Optional'}</Pill>
                          </td>
                          <td>
                            <Pill tone={meta.tone} icon={meta.icon}>
                              {meta.label}
                            </Pill>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
        </div>

        {/* Side column */}
        <div className="quest-col-side">
          <Card
            title="Blockers"
            actions={<Pill tone={data.blockers.length > 0 ? 'danger' : 'ok'} dot>{data.blockers.length > 0 ? `${data.blockers.length} blocking` : 'None'}</Pill>}
          >
            {data.blockers.length === 0 ? (
              <p className="quest-none">
                <Icon name="check" size={14} /> No blockers are reported for the current step.
              </p>
            ) : (
              <ul className="quest-blocker-list">
                {data.blockers.map((b, i) => (
                  <li key={i}>
                    <Icon name="alertTriangle" size={15} />
                    <span>{b}</span>
                  </li>
                ))}
              </ul>
            )}
          </Card>

          <Card title="Active action">
            {!data.action ? (
              <EmptyState compact icon="package" title="No action recorded" hint="The inspector did not report an action for this step." />
            ) : (
              <div className="stack-sm">
                <dl className="kv kv-compact">
                  <div className="kv-row">
                    <dt>Action ID</dt>
                    <dd className="mono">{data.action.action_id !== null ? text(data.action.action_id) : '—'}</dd>
                  </div>
                  <div className="kv-row">
                    <dt>Target type</dt>
                    <dd className="mono">{data.action.target_type !== null ? text(data.action.target_type) : '—'}</dd>
                  </div>
                </dl>
                <details className="quest-action-tech">
                  <summary>Parameters &amp; server target (technical)</summary>
                  <dl className="kv kv-compact quest-action-tech-body">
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
                </details>
              </div>
            )}
          </Card>

          <Card title="Dependencies">
            <div className="panel-inset quest-inset">
              <DataValue value={data.dependencies} empty="No dependencies recorded" />
            </div>
            <p className="quest-foot-note">Next-task links from the task definition; empty means none recorded.</p>
          </Card>

          <details className="quest-tech">
            <summary>
              <Icon name="server" size={14} />
              Map &amp; temp team (technical)
            </summary>
            <dl className="kv kv-compact quest-tech-body">
              <div className="kv-row">
                <dt>Map ID</dt>
                <dd className="mono">{data.map_id !== null ? text(data.map_id) : '—'}</dd>
              </div>
              <div className="kv-row">
                <dt>Temp team</dt>
                <dd>
                  <div className="quest-inset quest-inset-sm">
                    <DataValue value={data.temp_team} empty="No temporary team" />
                  </div>
                </dd>
              </div>
            </dl>
          </details>

          <details className="quest-status-key">
            <summary>
              <Icon name="info" size={14} />
              What the condition statuses mean
            </summary>
            <ul className="quest-status-key-list">
              {STATUS_ORDER.map((status) => {
                const meta = STATUS_META[status];
                return (
                  <li key={status}>
                    <Pill tone={meta.tone} icon={meta.icon}>
                      {meta.label}
                    </Pill>
                    <span>{meta.meaning}</span>
                  </li>
                );
              })}
            </ul>
          </details>
        </div>
      </div>
    </div>
  );
}

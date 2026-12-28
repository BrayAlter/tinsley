import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';
import { api, downloadFromApi, toApiError } from '../api';
import { copyText, useAccounts, useAsync } from '../hooks';
import { normalizeQuestInspect } from '../normalize';
import type { QuestCondition, QuestInspect, ResolvedQuest } from '../types';
import { navigate } from '../router';
import type { Route } from '../router';
import { cx, fileStamp, fmtDateTime, fmtNumber, fmtRelative, heuristicTone, text, titleCase } from '../format';
import type { Tone } from '../format';
import { Icon } from '../components/Icons';
import type { IconName } from '../components/Icons';
import { AccountPicker } from '../components/AccountPicker';
import { DataValue } from '../components/DataValue';
import { useToast } from '../components/Toast';
import { useCapability, useDatabaseMode } from '../session';
import {
  CapabilityNotice,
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

function plural(count: number, one: string, many: string): string {
  return `${fmtNumber(count, true)} ${count === 1 ? one : many}`;
}

/**
 * Summary shown in the task list. Derived only from the verdicts and blockers the
 * inspector already reported; it never claims the task itself is complete.
 */
function taskOutcome(hasMain: boolean, conditions: QuestCondition[], blockers: string[]): { label: string; tone: Tone; icon: IconName; hint: string } {
  if (!hasMain) {
    return { label: 'Not reported', tone: 'muted', icon: 'minus', hint: 'The inspector reported no active main task.' };
  }
  if (blockers.length > 0) {
    return {
      label: 'Blocked',
      tone: 'danger',
      icon: 'ban',
      hint: `${plural(blockers.length, 'blocker is', 'blockers are')} reported for the current step.`,
    };
  }
  const failed = conditions.filter((c) => c.status === 'failed').length;
  if (failed > 0) {
    return { label: `${fmtNumber(failed, true)} failed`, tone: 'danger', icon: 'close', hint: `${plural(failed, 'condition check', 'condition checks')} did not hold.` };
  }
  const missing = conditions.filter((c) => c.status === 'missing_evidence').length;
  if (missing > 0) {
    return { label: 'Evidence missing', tone: 'violet', icon: 'file', hint: `${plural(missing, 'check is', 'checks are')} missing required evidence.` };
  }
  const unsupported = conditions.filter((c) => c.status === 'unsupported').length;
  if (unsupported > 0) {
    return { label: 'Unsupported checks', tone: 'warn', icon: 'ban', hint: `${plural(unsupported, 'predicate', 'predicates')} the server cannot evaluate yet.` };
  }
  if (conditions.length === 0) {
    return { label: 'No checks reported', tone: 'muted', icon: 'help', hint: 'The inspector returned no condition checks for this task.' };
  }
  const notVerified = conditions.filter((c) => c.status !== 'verified').length;
  if (notVerified > 0) {
    return { label: 'Unverified', tone: 'muted', icon: 'help', hint: `${plural(notVerified, 'condition check has', 'condition checks have')} no verified verdict.` };
  }
  return {
    label: 'Conditions verified',
    tone: 'ok',
    icon: 'check',
    hint: 'Every reported condition check is verified. This describes the condition verdicts only, not task completion.',
  };
}

export function QuestsPage({ route }: { route: Route }) {
  const toast = useToast();
  const { feature: questFeature, blocked: questBlocked } = useCapability('quest_inspector');
  const dbMode = useDatabaseMode();
  const accountsState = useAccounts();
  const queryAccount = route.query.account ?? '';
  const [account, setAccount] = useState(queryAccount);
  const [exporting, setExporting] = useState(false);

  useEffect(() => {
    setAccount(queryAccount);
  }, [queryAccount]);

  const state = useAsync<QuestInspect | null>(
    (signal) => {
      if (!account || questBlocked || dbMode) return Promise.resolve(null);
      return api<unknown>(`/api/quests/inspect?account=${encodeURIComponent(account)}`, { signal }).then(normalizeQuestInspect);
    },
    [account, questBlocked, dbMode],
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
      description="Read-only view of an account's quest progression: resolved quest names, objectives and locations with each condition's verification status and any blockers."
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
          <button type="button" className="btn btn-sm" onClick={() => void copyJson()} disabled={!data} title="Copy the inspector response as JSON">
            <Icon name="copy" size={14} />
            Copy JSON
          </button>
          <button
            type="button"
            className="btn btn-sm btn-primary"
            onClick={() => void exportJson()}
            disabled={!account || !data || exporting || questBlocked}
            title="Download the inspector JSON for the selected account"
          >
            {exporting ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="download" size={15} />}
            {exporting ? 'Exporting…' : 'Export JSON'}
          </button>
        </>
      }
    />
  );

  return (
    <div className="quests-page fq-page">
      {header}
      <CapabilityNotice id="quest_inspector" />

      {dbMode ? (
        <InlineAlert tone="warn" icon="ban" compact title="Quest inspector fails closed in database mode">
          Quest state inspection reads local save files and gameplay tables. Blueprint has no SELECT grant on{' '}
          <span className="mono">game.quest_states</span>/<span className="mono">game.quest_completions</span>, so account inspection and export return{' '}
          <span className="mono">503 DB_MODE_UNAVAILABLE</span> instead of reading local saves.
        </InlineAlert>
      ) : null}

      {questBlocked ? (
        <InlineAlert tone="warn" icon="ban" compact title="Quest inspector is unavailable in this build">
          {questFeature?.note || 'The backend reports the quest inspector capability as unavailable.'}
        </InlineAlert>
      ) : null}

      <section className="fq-target" aria-label="Account selection">
        <div className="fq-target-head">
          <span className="fq-target-kicker">Inspection target</span>
          <h2 className="fq-target-title">Account</h2>
          <p className="fq-target-sub">Read-only inspection</p>
          {account ? (
            <button type="button" className="btn btn-sm btn-ghost fq-clear" onClick={() => chooseAccount([])}>
              Clear selection
            </button>
          ) : null}
        </div>
        <div className="fq-target-body">
          <div className="fq-picker-wrap">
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
        </div>
      </section>

      {dbMode ? null : questBlocked ? null : !account ? (
        <div className="card fq-empty-card">
          <EmptyState
            icon="map"
            title="Choose an account to inspect"
            hint="Pick an account above to read its current task, step, action, condition checks and blockers."
          />
        </div>
      ) : state.loading && !state.data ? (
        <div className="card fq-empty-card">
          <SkeletonRows rows={8} />
        </div>
      ) : state.error && !state.data ? (
        state.error.status === 404 ? (
          <div className="card fq-empty-card">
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
/* Field-plan panel                                                    */
/* ------------------------------------------------------------------ */

function PlanPanel({
  title,
  meta,
  className,
  bodyClassName,
  children,
}: {
  title: ReactNode;
  meta?: ReactNode;
  className?: string;
  bodyClassName?: string;
  children: ReactNode;
}) {
  return (
    <section className={cx('fq-panel', className)}>
      <header className="fq-panel-head">
        <div className="fq-panel-title-row">
          <span className="fq-panel-mark" aria-hidden="true" />
          <h2 className="fq-panel-title">{title}</h2>
        </div>
        {meta ? <div className="fq-panel-meta">{meta}</div> : null}
      </header>
      <div className={cx('fq-panel-body', bodyClassName)}>{children}</div>
    </section>
  );
}

/* ------------------------------------------------------------------ */
/* Progression stepper                                                 */
/* ------------------------------------------------------------------ */

function QuestStepper({ stepIdx, totalSteps, completed }: { stepIdx: number | null; totalSteps: number | null; completed: boolean }) {
  if (totalSteps === null || totalSteps <= 0) {
    return <p className="fq-step-note">The inspector did not report a step count for this task.</p>;
  }
  const inRange = stepIdx !== null && stepIdx >= 0 && stepIdx < totalSteps;
  const current = inRange ? (stepIdx as number) : -1;

  if (totalSteps > 14) {
    const pct = current >= 0 && totalSteps > 1 ? (current / (totalSteps - 1)) * 100 : 0;
    return (
      <div className="fq-track">
        <div className="fq-track-bar" role="img" aria-label={current >= 0 ? `Step ${current + 1} of ${totalSteps}` : `Step position not reported; ${totalSteps} steps`}>
          <span className="fq-track-fill" style={{ width: `${pct}%` }} />
          {current >= 0 ? <span className="fq-track-dot" style={{ left: `${pct}%` }} /> : null}
        </div>
        <span className="fq-track-text">
          Step <strong className="mono">{current >= 0 ? fmtNumber(current + 1, true) : '—'}</strong> of <span className="mono">{fmtNumber(totalSteps, true)}</span>
        </span>
      </div>
    );
  }

  return (
    <ol className="fq-steps" aria-label="Task step progression">
      {Array.from({ length: totalSteps }, (_, i) => {
        const state = current < 0 ? 'unknown' : i < current ? 'done' : i === current ? 'current' : 'upcoming';
        return (
          <li key={i} className={cx('fq-step', `is-${state}`)} aria-current={state === 'current' && !completed ? 'step' : undefined}>
            <span className="fq-step-node" aria-hidden="true">
              {state === 'done' ? <Icon name="check" size={11} strokeWidth={2.4} /> : fmtNumber(i + 1, true)}
            </span>
            <span className="fq-step-text">
              <span className="fq-step-label">Step {i + 1}</span>
              {state === 'current' ? (
                <span className={cx('fq-step-tag', completed && 'is-recorded')}>{completed ? 'Last recorded' : 'Current'}</span>
              ) : state === 'done' ? (
                <span className="fq-step-tag is-done">Passed</span>
              ) : null}
            </span>
          </li>
        );
      })}
    </ol>
  );
}

function presentTrackedBeyondActive(tracked: ResolvedQuest[], active: ResolvedQuest[]): ResolvedQuest[] {
  const activeIds = new Set(active.map((q) => text(q.task_id)));
  return tracked.filter((q) => !activeIds.has(text(q.task_id)) && q.status === 'completed');
}

/* ------------------------------------------------------------------ */
/* Quest view                                                          */
/* ------------------------------------------------------------------ */

function QuestView({ data }: { data: QuestInspect }) {
  const main = data.main_task;
  const stepIdx = main ? main.step_idx ?? main.step_index ?? null : null;
  const totalSteps = main ? main.total_steps : null;
  const stepNumber = stepIdx !== null && totalSteps !== null && totalSteps > 0 && stepIdx < totalSteps ? stepIdx + 1 : null;
  const stepText = stepNumber !== null ? `${fmtNumber(stepNumber, true)} / ${fmtNumber(totalSteps ?? 0, true)}` : '—';
  const mainName = main?.display_name || main?.name || (main ? `Quest #${text(main.task_id)}` : null);
  const mainStatus = main?.status ?? null;
  const mainCompleted = mainStatus === 'completed' || main?.is_active === false;
  const mainStatusLabel = mainCompleted ? 'Completed' : mainStatus === 'active' || main ? 'In progress' : null;
  const locationLabel = data.location?.display_name || data.map_name || null;
  const mainObjectives = main?.objectives && main.objectives.length > 0 ? main.objectives : main?.objective ? [main.objective] : [];
  const selectionLabels: Record<string, string> = {
    tracked_active: 'Tracked active quest',
    active_main: 'Active main progression',
    active_side: 'Active side quest',
    available_progression: 'Available progression',
    completed_history: 'Completed quest history',
    none: 'No recorded progression',
  };
  const selectionLabel = data.primary_selection ? selectionLabels[data.primary_selection.category] ?? data.primary_selection.category : 'Main story cursor';
  const activeQuests = data.quests?.active ?? [];
  const trackedQuests = data.quests?.tracked ?? [];
  const acceptedQuests = data.quests?.accepted ?? [];

  const counts = new Map<string, number>();
  for (const status of STATUS_ORDER) counts.set(status, 0);
  for (const c of data.conditions) counts.set(c.status, (counts.get(c.status) ?? 0) + 1);
  const otherStatuses = Array.from(counts.keys()).filter((s) => !(STATUS_ORDER as readonly string[]).includes(s) && (counts.get(s) ?? 0) > 0);
  const legendKeys = [...STATUS_ORDER, ...otherStatuses];
  const verifiedCount = counts.get('verified') ?? 0;
  const outcome = taskOutcome(Boolean(main), data.conditions, data.blockers);

  return (
    <div className="fq-view">
      {/* Progression */}
      <section className="fq-hero" aria-label="Quest progression">
        <div className="fq-hero-top">
          <div className="fq-hero-main">
            <div className="fq-hero-kicker">
              <span className="fq-hero-kicker-mark" aria-hidden="true" />
              <span>Quest inspector</span>
              <span className="fq-hero-kicker-sep" aria-hidden="true">/</span>
              <span>{selectionLabel}</span>
            </div>
            {main ? (
              <div className="fq-hero-title-row">
                <h2 className="fq-hero-title">{mainName}</h2>
                <Pill tone={mainCompleted ? 'ok' : 'gold'} icon={mainCompleted ? 'check' : 'activity'}>
                  {mainStatusLabel}
                </Pill>
              </div>
            ) : (
              <h2 className="fq-hero-title is-empty">No main story cursor recorded</h2>
            )}
            {main ? (
              <>
                {main.category || main.area || main.set_name ? (
                  <div className="pill-row fq-hero-pills">
                    {main.category ? <Pill tone="muted">{main.category}</Pill> : null}
                    {main.set_name ? <Pill tone="muted">{main.set_name}</Pill> : null}
                    {main.area && main.area !== locationLabel ? <Pill tone="muted" icon="map">{main.area}</Pill> : null}
                    {locationLabel ? <Pill tone="muted" icon="map" title="Current map">{locationLabel}</Pill> : null}
                  </div>
                ) : null}
                <div className="fq-objective-block">
                  <span className="fq-objective-label">{mainCompleted ? 'Final objective' : 'Current objective'}</span>
                  {mainObjectives.length > 0 ? (
                    <ul className="fq-objective-list">
                      {mainObjectives.map((o, i) => (
                        <li key={i}>{o}</li>
                      ))}
                    </ul>
                  ) : (
                    <span className="fq-objective-missing">No authored objective description for this step.</span>
                  )}
                </div>
                {main.description ? <p className="fq-hero-note fq-quest-description">{main.description}</p> : null}
                <dl className="fq-facts">
                  <div className="fq-fact">
                    <dt>Step</dt>
                    <dd className="mono">{stepText}</dd>
                  </div>
                  <div className="fq-fact">
                    <dt>Task ID</dt>
                    <dd className="mono">#{text(main.task_id)}</dd>
                  </div>
                  <div className="fq-fact">
                    <dt>Step ID</dt>
                    <dd className="mono">{main.step_id !== null ? text(main.step_id) : '—'}</dd>
                  </div>
                  <div className="fq-fact">
                    <dt>Location</dt>
                    <dd>{locationLabel || <span className="mono">#{text(data.map_id ?? '—')}</span>}</dd>
                  </div>
                </dl>
              </>
            ) : null}
            {!main ? (
              <p className="fq-hero-note">No main story cursor is recorded for this account. The checks below still reflect recorded evidence.</p>
            ) : null}
          </div>

          <dl className="fq-figures">
            <div className="fq-figure">
              <dt>Conditions</dt>
              <dd>{fmtNumber(data.conditions.length, true)}</dd>
            </div>
            <div className="fq-figure">
              <dt>Verified</dt>
              <dd>
                {fmtNumber(verifiedCount, true)}
                <span className="fq-figure-of">of {fmtNumber(data.conditions.length, true)}</span>
              </dd>
            </div>
            <div className="fq-figure">
              <dt>Blockers</dt>
              <dd className={cx(data.blockers.length > 0 && 'is-alert')}>{fmtNumber(data.blockers.length, true)}</dd>
            </div>
            <div className="fq-figure">
              <dt>Actions</dt>
              <dd>{fmtNumber(data.actions.length, true)}</dd>
            </div>
          </dl>
        </div>

        {main ? (
          <div className="fq-progress">
            <div className="fq-progress-head">
              <span className="fq-progress-label">Progression</span>
              {stepIdx !== null && totalSteps !== null && totalSteps > 0 && stepIdx >= totalSteps ? (
                <span className="fq-step-note is-warn">
                  Recorded step index {stepIdx} is outside the {totalSteps}-step task definition.
                </span>
              ) : null}
            </div>
            <QuestStepper stepIdx={stepIdx} totalSteps={totalSteps} completed={mainCompleted} />
          </div>
        ) : null}
      </section>

      <div className="fq-grid">
        {/* Main column */}
        <div className="fq-col-main">
          <PlanPanel
            title="Condition evidence"
            meta={<span className="fq-panel-count">{plural(data.conditions.length, 'check', 'checks')}</span>}
            className="fq-panel-conditions"
          >
            <div className="fq-legend" aria-label="Condition status counts">
              {legendKeys.map((status) => {
                const meta = statusMeta(status);
                const count = counts.get(status) ?? 0;
                return (
                  <span className={cx('fq-legend-item', count === 0 && 'is-zero')} key={status}>
                    <Pill tone={meta.tone} icon={meta.icon}>
                      {meta.label}
                    </Pill>
                    <span className="fq-legend-count mono">{fmtNumber(count, true)}</span>
                  </span>
                );
              })}
            </div>

            {data.conditions.length === 0 ? (
              <EmptyState compact icon="help" title="No conditions reported" hint="The inspector returned no condition checks for this step." />
            ) : (
              <ul className="fq-cond-list">
                {data.conditions.map((c, i) => {
                  const meta = statusMeta(c.status);
                  return (
                    <li className={cx('fq-cond', `is-${meta.tone}`)} key={`${c.kind}-${i}`}>
                      <span className="fq-cond-mark" aria-hidden="true">
                        <Icon name={meta.icon} size={14} strokeWidth={2.2} />
                      </span>
                      <div className="fq-cond-main">
                        <div className="fq-cond-top">
                          <span className="fq-cond-kind" title={c.kind}>
                            {kindLabel(c.kind)}
                          </span>
                          <Pill tone={meta.tone} icon={meta.icon} title={meta.meaning}>
                            {meta.label}
                          </Pill>
                        </div>
                        <div className="fq-cond-detail">
                          <DataValue value={c.detail} empty="No detail provided" />
                        </div>
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}

            {data.conditions.length > 0 ? (
              <p className="fq-panel-note">
                Verdicts are shown as the inspector reported them against recorded evidence; this view does not re-evaluate conditions.
              </p>
            ) : null}
          </PlanPanel>

          <PlanPanel
            title="Task actions"
            meta={<span className="fq-panel-count">{plural(data.actions.length, 'entry', 'entries')}</span>}
            className="fq-panel-actions"
            bodyClassName="fq-panel-body-flush"
          >
            {data.actions.length === 0 ? (
              <div className="fq-panel-pad">
                <EmptyState compact icon="list" title="No actions listed" hint="The inspector returned no action entries for this step." />
              </div>
            ) : (
              <div className="fq-table-scroll">
                <table className="table table-compact fq-table">
                  <thead>
                    <tr>
                      <th scope="col">Action</th>
                      <th scope="col">Target type</th>
                      <th scope="col">Required</th>
                      <th scope="col">Status</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.actions.map((a, i) => {
                      const meta = statusMeta(a.status);
                      return (
                        <tr key={`${text(a.action_id)}-${i}`}>
                          <td>
                            <span className="pl-two-line">
                              <span className="pl-primary">{a.description || 'No authored action description'}</span>
                              <span className="pl-secondary mono">Action #{text(a.action_id)}</span>
                            </span>
                          </td>
                          <td className="mono">{a.target_type !== null ? text(a.target_type) : '—'}</td>
                          <td>
                            <Pill tone={a.necessary ? 'gold' : 'muted'}>{a.necessary ? 'Necessary' : 'Optional'}</Pill>
                          </td>
                          <td>
                            <Pill tone={meta.tone} icon={meta.icon} title={meta.meaning}>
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
          </PlanPanel>
        </div>

        {/* Side column */}
        <div className="fq-col-side">
          <PlanPanel
            title="Quest state"
            meta={<span className="fq-panel-count">{main ? mainStatusLabel : 'None reported'}</span>}
            className="fq-panel-tasks"
          >
            <ul className="fq-task-list">
              {main ? (
                <li className={cx('fq-task-row', mainCompleted ? 'is-completed' : 'is-active')}>
                  <span className="fq-task-node" aria-hidden="true">
                    <Icon name={mainCompleted ? 'check' : 'diamond'} size={11} />
                  </span>
                  <div className="fq-task-main">
                    <span className="fq-task-name">{mainName}</span>
                    <span className="fq-task-meta">
                      {main.category || 'Quest'} · Step {stepText}
                      {main.area ? ` · ${main.area}` : ''}
                    </span>
                    <span className="fq-task-meta mono">
                      #{text(main.task_id)} · Step ID {main.step_id !== null ? text(main.step_id) : '—'}
                    </span>
                  </div>
                  <Pill tone={mainCompleted ? 'ok' : 'gold'} icon={mainCompleted ? 'check' : 'activity'}>
                    {mainStatusLabel}
                  </Pill>
                </li>
              ) : (
                <li className="fq-task-row is-empty">
                  <span className="fq-task-node" aria-hidden="true">
                    <Icon name="minus" size={11} />
                  </span>
                  <div className="fq-task-main">
                    <span className="fq-task-name">No main story cursor recorded</span>
                    <span className="fq-task-meta">No task identifier in this inspection</span>
                  </div>
                  <Pill tone={outcome.tone} icon={outcome.icon} title={outcome.hint}>
                    {outcome.label}
                  </Pill>
                </li>
              )}
            </ul>
            <div className="fq-inset">
              <span className="mini-label">Condition evidence verdict</span>
              <div className="pill-row">
                <Pill tone={outcome.tone} icon={outcome.icon} title={outcome.hint}>
                  {outcome.label}
                </Pill>
                <span className="muted-text small">{outcome.hint}</span>
              </div>
            </div>
            <p className="fq-task-note">
              Completion comes from the save&apos;s finished/completed task lists. The condition verdict above describes the recorded step evidence only and never
              turns a completed quest into an active one.
            </p>

            <div className="fq-active-quests">
              {data.primary_selection ? (
                <div className="fq-inset" aria-label="Quest prioritization">
                  <span className="mini-label">Inspector priority</span>
                  <div className="pill-row">
                    <Pill tone="gold">{selectionLabel}</Pill>
                    <span className="muted-text small">{data.primary_selection.reason}</span>
                  </div>
                  {data.persisted_pointer && data.persisted_pointer.task_id ? (
                    <p className="muted-text small" style={{ margin: '4px 0 0' }}>
                      Persisted task pointer: #{text(data.persisted_pointer.task_id)} · {data.persisted_pointer.completed ? 'completed' : 'active'}
                      {data.persisted_pointer.completed && data.primary_selection.category !== 'completed_history'
                        ? ' - historical pointer, not presented as the current objective.'
                        : ''}
                    </p>
                  ) : null}
                  <p className="muted-text small" style={{ margin: '4px 0 0' }}>
                    Priority: {data.primary_selection.priority_order.map((p) => selectionLabels[p] ?? p.replace(/_/g, ' ')).join(' → ')}
                  </p>
                </div>
              ) : null}
              <h3 className="fq-tech-title">Active quests</h3>
              {activeQuests.length === 0 ? (
                <p className="muted-text small">No active tracked or side quests reported.</p>
              ) : (
                <ul className="fq-active-list">
                  {activeQuests.map((q, i) => (
                    <li key={`${text(q.task_id)}-${i}`} className="fq-active-item">
                      <div className="fq-active-head">
                        <span className="fq-active-name">{q.display_name}</span>
                        {q.category ? <Pill tone="muted">{q.category}</Pill> : null}
                        {q.tracked ? <Pill tone="gold">Tracked</Pill> : null}
                      </div>
                      <span className="fq-active-objective">{(q.objectives && q.objectives.length > 0 ? q.objectives.join(' · ') : q.objective) || 'No authored objective description'}</span>
                      <span className="fq-active-meta mono">
                        #{text(q.task_id)}
                        {q.step_id !== null && q.step_id !== undefined ? ` / S${text(q.step_id)}` : ''}
                        {q.area ? ` · ${q.area}` : ''}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
              {presentTrackedBeyondActive(trackedQuests, activeQuests).length > 0 ? (
                <details className="fq-details fq-details-tight">
                  <summary>Completed tracked quests</summary>
                  <ul className="fq-active-list">
                    {presentTrackedBeyondActive(trackedQuests, activeQuests).map((q, i) => (
                      <li key={`${text(q.task_id)}-${i}`} className="fq-active-item">
                        <div className="fq-active-head">
                          <span className="fq-active-name">{q.display_name}</span>
                          <Pill tone="ok">Completed</Pill>
                          <span className="fq-active-meta mono">#{text(q.task_id)}</span>
                        </div>
                      </li>
                    ))}
                  </ul>
                </details>
              ) : null}
              {acceptedQuests.length > 0 ? (
                <details className="fq-details fq-details-tight">
                  <summary>Accepted quests</summary>
                  <ul className="fq-active-list">
                    {acceptedQuests.map((q, i) => (
                      <li key={`${text(q.task_id)}-${i}`} className="fq-active-item">
                        <div className="fq-active-head">
                          <span className="fq-active-name">{q.display_name}</span>
                          <Pill tone={q.status === 'completed' ? 'ok' : 'muted'}>{q.status === 'completed' ? 'Completed' : 'Accepted'}</Pill>
                          <span className="fq-active-meta mono">#{text(q.task_id)}</span>
                        </div>
                        <span className="fq-active-objective">{(q.objectives && q.objectives.length > 0 ? q.objectives.join(' · ') : q.objective) || 'No authored objective description'}</span>
                      </li>
                    ))}
                  </ul>
                </details>
              ) : null}
            </div>
          </PlanPanel>

          <PlanPanel
            title="Blockers"
            meta={
              <Pill tone={data.blockers.length > 0 ? 'danger' : 'ok'} dot>
                {data.blockers.length > 0 ? `${data.blockers.length} blocking` : 'None'}
              </Pill>
            }
            className="fq-panel-blockers"
          >
            {data.blockers.length === 0 ? (
              <p className="fq-none">
                <Icon name="check" size={14} /> No blockers are reported for the current step.
              </p>
            ) : (
              <ul className="fq-blocker-list">
                {data.blockers.map((b, i) => (
                  <li key={i}>
                    <Icon name="alertTriangle" size={15} />
                    <span>{b}</span>
                  </li>
                ))}
              </ul>
            )}
          </PlanPanel>

          <PlanPanel title="Active action" className="fq-panel-active">
            {!data.action ? (
              <EmptyState compact icon="package" title="No action recorded" hint="The inspector did not report an action for this step." />
            ) : (
              <div className="fq-stack">
                <dl className="kv kv-compact fq-kv">
                  <div className="kv-row">
                    <dt>Objective / action</dt>
                    <dd>{data.action.description || 'No authored action description'}</dd>
                  </div>
                  <div className="kv-row">
                    <dt>Action ID</dt>
                    <dd className="mono">{data.action.action_id !== null ? text(data.action.action_id) : '—'}</dd>
                  </div>
                  <div className="kv-row">
                    <dt>Target type</dt>
                    <dd className="mono">{data.action.target_type !== null ? text(data.action.target_type) : '—'}</dd>
                  </div>
                </dl>
                <details className="fq-details fq-details-tight">
                  <summary>Parameters &amp; server target (technical)</summary>
                  <dl className="kv kv-compact fq-details-body">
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
          </PlanPanel>

          <PlanPanel title="Dependencies" className="fq-panel-deps">
            <div className="fq-inset">
              <DataValue value={data.dependencies} empty="No dependencies recorded" />
            </div>
            <p className="fq-foot-note">Next-task links from the task definition; empty means none recorded.</p>
          </PlanPanel>

          <div className="fq-tech">
            <h3 className="fq-tech-title">
              <Icon name="server" size={14} />
              Technical data
            </h3>
            <details className="fq-details">
              <summary>Map &amp; temp team (technical)</summary>
              <dl className="kv kv-compact fq-details-body">
                <div className="kv-row">
                  <dt>Location</dt>
                  <dd>{locationLabel || 'Unresolved location name'}{data.location?.kind_label ? ` · ${data.location.kind_label}` : ''}</dd>
                </div>
                <div className="kv-row">
                  <dt>Map ID</dt>
                  <dd className="mono">{data.map_id !== null ? text(data.map_id) : '—'}</dd>
                </div>
                <div className="kv-row">
                  <dt>Temp team</dt>
                  <dd>
                    <div className="fq-inset fq-inset-sm">
                      <DataValue value={data.temp_team} empty="No temporary team" />
                    </div>
                  </dd>
                </div>
              </dl>
            </details>
            <details className="fq-details">
              <summary>
                <Icon name="info" size={14} />
                What the condition statuses mean
              </summary>
              <ul className="fq-status-key">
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
    </div>
  );
}

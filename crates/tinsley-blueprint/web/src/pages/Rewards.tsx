import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ApiError, api, toApiError } from '../api';
import { useAsync, useDebounced } from '../hooks';
import { hasPolicyShape, normalizeCatalogMeta, normalizePolicy, normalizeRewardPreview } from '../normalize';
import { coerceItemId } from '../dev';
import { fallbackItemLabel, rememberItems, useItemName, useItemNames } from '../names';
import type { CatalogItem, CatalogMeta, Id, RewardPolicy, RewardPreview, RewardSourceRule } from '../types';
import { navigate, routeHref } from '../router';
import type { Route } from '../router';
import { isAdminRole, useCapability, useSession } from '../session';
import { cx, fmtDateTime, fmtMultiplier, fmtNumber, fmtRelative, text } from '../format';
import { Icon } from '../components/Icons';
import { ItemIcon, ItemPicker, RarityPill } from '../components/CatalogBits';
import { NumberField } from '../components/NumberField';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { DataValue } from '../components/DataValue';
import { useToast } from '../components/Toast';
import { CapabilityNotice, Card, EmptyState, ErrorState, Field, InlineAlert, PageHeader, Pill, SkeletonRows, Tabs } from '../components/ui';
import { EconomyPanel } from './EconomyPanel';

export function RewardsPage({ route }: { route: Route }) {
  const tab = route.query.tab === 'economy' ? 'economy' : 'policy';
  const setTab = (next: string) => navigate(next === 'economy' ? 'rewards?tab=economy' : 'rewards', { replace: true });

  return (
    <div className="rewards-page">
      <PageHeader
        eyebrow={null}
        title="Rewards & Economy"
        description="Tune reward quantities deterministically and manage economy profiles. Changes are versioned and never affect already-claimed rewards."
      />
      <div className="page-tabs">
        <Tabs
          ariaLabel="Rewards and economy sections"
          value={tab}
          onChange={setTab}
          tabs={[
            { value: 'policy', label: 'Reward policy' },
            { value: 'economy', label: 'Economy profiles' },
          ]}
        />
      </div>
      {tab === 'economy' ? <EconomyPanel /> : <PolicyPanel />}
    </div>
  );
}

/* ================================================================== */
/* Policy panel                                                        */
/* ================================================================== */

const PRESETS = [1, 2, 3, 5, 10];

/** The 11 catalog category ids accepted by the reward policy (backend catalog.rs CATEGORY_IDS). */
const CATEGORY_IDS = [
  'characters',
  'motives',
  'implements',
  'epiphanies',
  'catalysts',
  'equipment',
  'materials',
  'consumables',
  'currencies',
  'quest_items',
  'other',
] as const;
const CATEGORY_ID_SET = new Set<string>(CATEGORY_IDS);
const MAX_MULTIPLIER_CEILING = 10000;
const MAX_ADDITION_COUNT = 999_999;
const MAX_BASE_REWARD_COUNT = 1_000_000_000;

function MultiplierEditor({
  id,
  label,
  hint,
  value,
  onChange,
  allowEmpty,
  placeholder,
  presets = PRESETS,
}: {
  id: string;
  label: string;
  hint?: string;
  value: number | null;
  onChange: (value: number | null) => void;
  allowEmpty?: boolean;
  placeholder?: string;
  presets?: number[];
}) {
  return (
    <Field label={label} htmlFor={id} hint={hint}>
      <NumberField
        id={id}
        value={value}
        onChange={onChange}
        allowEmpty={allowEmpty}
        min={0}
        placeholder={placeholder ?? '1'}
        presets={presets}
        presetLabel={`${label} presets`}
      />
    </Field>
  );
}

/** Deterministic canonical form used only for dirty-checking drafts against saved state. */
function canonicalPolicy(p: RewardPolicy): string {
  const categories: Record<string, number> = {};
  for (const key of Object.keys(p.categories).sort()) categories[key] = p.categories[key];
  const sources: Record<string, unknown> = {};
  for (const key of Object.keys(p.sources).sort()) {
    const s = p.sources[key];
    sources[key] = {
      multiplier: s.multiplier ?? null,
      additions: s.additions.map((a) => `${text(a.item_id)}:${a.count}`),
      removals: s.removals.map(text).sort(),
      replacements: s.replacements.map((r) => `${text(r.from_item_id)}>${text(r.to_item_id)}:${r.count}`).sort(),
    };
  }
  return JSON.stringify({
    global: [p.global.item_multiplier, p.global.currency_multiplier, p.global.exp_multiplier],
    categories,
    sources,
    protected: p.protected_item_ids.map(text).sort(),
    limits: p.limits.max_multiplier,
  });
}

function validateDraft(draft: RewardPolicy): string[] {
  const issues: string[] = [];
  const max = draft.limits.max_multiplier;
  if (!Number.isFinite(max) || max <= 0 || max > MAX_MULTIPLIER_CEILING) {
    issues.push(`Max multiplier must be greater than 0 and at most ${MAX_MULTIPLIER_CEILING} (got ${max}).`);
  }
  const effectiveMax = Number.isFinite(max) && max > 0 ? max : MAX_MULTIPLIER_CEILING;
  const check = (label: string, value: number | null | undefined, allowEmpty = false) => {
    if (value === null || value === undefined) {
      if (!allowEmpty) issues.push(`${label} is required.`);
      return;
    }
    if (!Number.isFinite(value) || value <= 0) {
      issues.push(`${label} must be greater than 0.`);
      return;
    }
    if (value > effectiveMax) issues.push(`${label} (×${fmtMultiplier(value)}) exceeds the configured limit of ×${fmtMultiplier(effectiveMax)}.`);
    else if (value > MAX_MULTIPLIER_CEILING) issues.push(`${label} must not exceed ×${MAX_MULTIPLIER_CEILING}.`);
  };
  check('Item multiplier', draft.global.item_multiplier);
  check('Currency multiplier', draft.global.currency_multiplier);
  check('EXP multiplier', draft.global.exp_multiplier);
  for (const [cat, value] of Object.entries(draft.categories)) {
    if (!CATEGORY_ID_SET.has(cat)) {
      issues.push(
        `Category “${cat}” is not one of the 11 known catalog categories (${CATEGORY_IDS.join(', ')}). Remove this override before saving.`,
      );
    }
    check(`Category “${cat}” multiplier`, value);
  }
  for (const [src, rule] of Object.entries(draft.sources)) {
    check(`Source “${src}” multiplier`, rule.multiplier, true);
    for (const add of rule.additions) {
      if (!Number.isInteger(add.count) || add.count < 1 || add.count > MAX_ADDITION_COUNT) {
        issues.push(`Source “${src}”: every addition needs a whole-number count between 1 and ${MAX_ADDITION_COUNT}.`);
      }
    }
    for (const rep of rule.replacements) {
      if (!Number.isInteger(rep.count) || rep.count < 1 || rep.count > MAX_ADDITION_COUNT) {
        issues.push(`Source “${src}”: every replacement needs a whole-number count between 1 and ${MAX_ADDITION_COUNT}.`);
      }
    }
  }
  return issues;
}

function PolicyPanel() {
  const { user } = useSession();
  const { feature: policyFeature, blocked: policyBlocked } = useCapability('reward_policy');
  const canEdit = isAdminRole(user.role) && !policyBlocked;
  const toast = useToast();
  const catalogMeta = useAsync<CatalogMeta>((signal) => api<CatalogMeta>('/api/catalog/meta', { signal }).then(normalizeCatalogMeta), []);

  const [saved, setSaved] = useState<RewardPolicy | null>(null);
  const [draft, setDraft] = useState<RewardPolicy | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<ApiError | null>(null);
  const [refreshing, setRefreshing] = useState(false);

  const load = useCallback(
    async (silent: boolean) => {
      if (silent) setRefreshing(true);
      else {
        setLoading(true);
        setLoadError(null);
      }
      try {
        const raw = await api<unknown>('/api/rewards/policy');
        const p = normalizePolicy(raw);
        setSaved(p);
        setDraft(p);
        setLoadError(null);
      } catch (err) {
        if (!silent) setLoadError(toApiError(err));
        else toast.push(toApiError(err).message, 'danger', 'Refresh failed');
      } finally {
        setLoading(false);
        setRefreshing(false);
      }
    },
    [toast],
  );

  useEffect(() => {
    void load(false);
  }, [load]);

  const dirty = Boolean(saved && draft) && canonicalPolicy(saved as RewardPolicy) !== canonicalPolicy(draft as RewardPolicy);
  const issues = useMemo(() => (draft ? validateDraft(draft) : []), [draft]);

  const update = useCallback(
    (fn: (d: RewardPolicy) => void) => {
      if (!canEdit) return;
      setDraft((prev) => {
        if (!prev) return prev;
        const next = JSON.parse(JSON.stringify(prev)) as RewardPolicy;
        fn(next);
        return next;
      });
    },
    [canEdit],
  );

  /* ------------------------------ dialogs ---------------------------- */
  const [saveOpen, setSaveOpen] = useState(false);
  const [reason, setReason] = useState('');
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);

  const [resetOpen, setResetOpen] = useState(false);
  const [resetting, setResetting] = useState(false);
  const [resetError, setResetError] = useState<string | null>(null);

  const openSave = () => {
    setReason('');
    setSaveError(null);
    setSaveOpen(true);
  };

  const savePolicy = async () => {
    if (!draft || saving) return;
    if (reason.trim().length < 3) {
      setSaveError('Add a short reason for this policy change (at least 3 characters).');
      return;
    }
    if (issues.length > 0) {
      setSaveError(issues[0]);
      return;
    }
    setSaving(true);
    setSaveError(null);
    try {
      const res = await api<unknown>('/api/rewards/policy', {
        method: 'PUT',
        body: { policy: draft, reason: reason.trim(), confirm: 'APPLY POLICY' },
      });
      let next: RewardPolicy | null = null;
      if (hasPolicyShape(res)) {
        const candidate = normalizePolicy(res);
        if (candidate.version > 0) next = candidate;
      }
      if (!next) {
        next = normalizePolicy(await api<unknown>('/api/rewards/policy'));
      }
      setSaved(next);
      setDraft(next);
      setSaving(false);
      setSaveOpen(false);
      setReason('');
      setSaveError(null);
      toast.push(`Policy v${next.version} is now in force. Previous versions remain immutable history.`, 'ok', 'Reward policy applied');
    } catch (err) {
      setSaveError(toApiError(err).message);
      setSaving(false);
    }
  };

  const resetPolicy = async () => {
    if (resetting) return;
    setResetting(true);
    setResetError(null);
    try {
      const res = await api<unknown>('/api/rewards/reset', { method: 'POST', body: { confirm: 'RESET POLICY' } });
      let next: RewardPolicy | null = null;
      if (hasPolicyShape(res)) {
        const candidate = normalizePolicy(res);
        if (candidate.version > 0) next = candidate;
      }
      if (!next) next = normalizePolicy(await api<unknown>('/api/rewards/policy'));
      setSaved(next);
      setDraft(next);
      setResetting(false);
      setResetOpen(false);
      toast.push('The default identity policy is active.', 'ok', 'Policy reset');
    } catch (err) {
      setResetError(toApiError(err).message);
      setResetting(false);
    }
  };

  const discard = () => {
    if (saved) setDraft(JSON.parse(JSON.stringify(saved)) as RewardPolicy);
  };

  /* ----------------------------- categories -------------------------- */
  const [catToAdd, setCatToAdd] = useState('');
  const metaCategories = catalogMeta.data?.categories ?? [];
  const categoryKeys = draft ? Object.keys(draft.categories).sort() : [];
  const availableCategories = metaCategories.filter((c) => draft && !(c.id in draft.categories));

  /* ------------------------------ sources ---------------------------- */
  const [newSource, setNewSource] = useState('');
  const [newSourceError, setNewSourceError] = useState<string | null>(null);
  const addSource = () => {
    const name = newSource.trim();
    if (!/^[a-zA-Z0-9_.-]+$/.test(name)) {
      setNewSourceError('Use letters, digits, underscores, dots or hyphens.');
      return;
    }
    if (draft && name in draft.sources) {
      setNewSourceError('That source already has a rule.');
      return;
    }
    update((d) => {
      d.sources[name] = { multiplier: null, additions: [], removals: [], replacements: [] };
    });
    setNewSource('');
    setNewSourceError(null);
  };

  if (loading && !draft) {
    return (
      <div className="card">
        <SkeletonRows rows={8} />
      </div>
    );
  }

  if (loadError && !draft) {
    return <ErrorState error={loadError} onRetry={() => void load(false)} title="Could not load the reward policy" />;
  }

  if (!draft || !saved) return null;

  const protectedSet = new Set(draft.protected_item_ids.map(text));

  return (
    <>
      <CapabilityNotice id="reward_policy" />

      {policyBlocked ? (
        <InlineAlert tone="warn" icon="ban" compact title="Reward policy is unavailable in this build">
          {policyFeature?.note || 'The backend reports the reward policy capability as unavailable. Editing and preview are disabled.'}
        </InlineAlert>
      ) : null}

      {!policyBlocked && !canEdit ? (
        <InlineAlert tone="info" icon="lock" title="View only">
          Editing the reward policy requires an owner or admin role. You can still inspect the policy and run previews.
        </InlineAlert>
      ) : null}

      <div className="policy-bar">
        <div className="policy-bar-item">
          <span className="mini-label">Active policy version</span>
          <span className="policy-version">v{saved.version}</span>
        </div>
        <div className="policy-bar-item">
          <span className="mini-label">Updated</span>
          <span>
            {fmtDateTime(saved.updated_at_ms)} <span className="muted-text">({fmtRelative(saved.updated_at_ms)})</span>
          </span>
        </div>
        <div className="policy-bar-item">
          <span className="mini-label">Multiplier limit</span>
          <span className="mono">×{fmtMultiplier(draft.limits.max_multiplier)}</span>
        </div>
        <div className="policy-bar-state">
          {refreshing ? (
            <span className="meta-stamp">
              <span className="spinner spinner-inline" aria-hidden="true" /> refreshing…
            </span>
          ) : null}
          {dirty ? (
            <Pill tone="warn" icon="edit">
              Unsaved draft · not saved · previewing draft
            </Pill>
          ) : (
            <Pill tone="ok" icon="check">
              No unsaved changes · preview uses active v{saved.version}
            </Pill>
          )}
        </div>
      </div>

      {dirty ? (
        <p className="policy-draft-note">
          <Icon name="edit" size={14} />
          <span>
            Previewing the draft is read-only. Saving applies it as <span className="mono">v{saved.version + 1}</span>; the active policy stays{' '}
            <span className="mono">v{saved.version}</span> until then.
          </span>
        </p>
      ) : null}

      <div className="grid grid-rewards">
        <div className="col-span-2 stack">
          <Card
            title="Policy definition"
            actions={
              <>
                <button type="button" className="btn btn-sm" onClick={discard} disabled={!dirty || !canEdit}>
                  Discard changes
                </button>
                <button type="button" className="btn btn-sm btn-primary" onClick={openSave} disabled={!dirty || !canEdit || issues.length > 0} title={issues[0] ?? (dirty ? 'Apply this policy' : 'No unsaved changes')}>
                  <Icon name="check" size={15} />
                  Save policy…
                </button>
              </>
            }
          >
            {issues.length > 0 ? (
              <div className="stack-sm">
                <InlineAlert tone="danger" compact title={`${issues.length} validation issue${issues.length === 1 ? '' : 's'} must be resolved before saving`}>
                  <ul className="plain-list">
                    {issues.slice(0, 6).map((m, i) => (
                      <li key={i}>{m}</li>
                    ))}
                    {issues.length > 6 ? <li>+{issues.length - 6} more…</li> : null}
                  </ul>
                </InlineAlert>
              </div>
            ) : null}

            <fieldset className="plain-fieldset stack-lg" disabled={!canEdit}>
              {/* Global multipliers */}
              <section className="policy-section" aria-labelledby="pol-global-title">
                <div className="policy-section-head">
                  <h3 id="pol-global-title" className="policy-section-title">
                    Global multipliers
                  </h3>
                  <p className="policy-section-hint">Applied first to every reward of that kind, before category and source rules.</p>
                </div>
                <div className="mult-grid">
                  <MultiplierEditor
                    id="pol-item-mult"
                    label="Item multiplier"
                    hint="Scales item counts."
                    value={draft.global.item_multiplier}
                    onChange={(v) => update((d) => { d.global.item_multiplier = v ?? 0; })}
                  />
                  <MultiplierEditor
                    id="pol-currency-mult"
                    label="Currency multiplier"
                    hint="Scales currency rewards."
                    value={draft.global.currency_multiplier}
                    onChange={(v) => update((d) => { d.global.currency_multiplier = v ?? 0; })}
                  />
                  <MultiplierEditor
                    id="pol-exp-mult"
                    label="EXP multiplier"
                    hint="Scales experience rewards."
                    value={draft.global.exp_multiplier}
                    onChange={(v) => update((d) => { d.global.exp_multiplier = v ?? 0; })}
                  />
                </div>
              </section>

              {/* Category overrides */}
              <section className="policy-section" aria-labelledby="pol-cat-title">
                <div className="policy-section-head">
                  <h3 id="pol-cat-title" className="policy-section-title">
                    Category overrides
                  </h3>
                  <p className="policy-section-hint">
                    A category multiplier <strong>replaces</strong> the global multiplier for items in that category. Empty inherits the global multiplier.
                  </p>
                </div>
                {categoryKeys.length === 0 ? (
                  <p className="muted-text">No category overrides are defined.</p>
                ) : (
                  <div className="policy-rows">
                    {categoryKeys.map((cat) => {
                      const label = metaCategories.find((c) => c.id === cat)?.label ?? cat;
                      return (
                        <div className="policy-row" key={cat}>
                          <div className="policy-row-label">
                            <span className="policy-row-name">{label}</span>
                            <span className="mono muted-text small">{cat}</span>
                          </div>
                          <div className="policy-row-control">
                            <NumberField
                              value={draft.categories[cat] ?? null}
                              onChange={(v) => update((d) => { if (v === null) delete d.categories[cat]; else d.categories[cat] = v; })}
                              allowEmpty
                              min={0}
                              placeholder="inherit"
                              presets={PRESETS}
                              size="sm"
                              ariaLabel={`${label} multiplier`}
                            />
                          </div>
                          <button type="button" className="icon-btn" onClick={() => update((d) => { delete d.categories[cat]; })} aria-label={`Remove ${label} override`} title="Remove override">
                            <Icon name="trash" size={15} />
                          </button>
                        </div>
                      );
                    })}
                  </div>
                )}
                <div className="add-row">
                  <label className="sr-only" htmlFor="pol-add-category">
                    Category to add
                  </label>
                  <select id="pol-add-category" className="select select-sm" value={catToAdd} onChange={(e) => setCatToAdd(e.target.value)} disabled={availableCategories.length === 0}>
                    <option value="">{availableCategories.length === 0 ? (catalogMeta.loading ? 'Loading categories…' : 'No more catalog categories') : 'Choose a category…'}</option>
                    {availableCategories.map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.label} ({c.id})
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={!catToAdd}
                    onClick={() => {
                      if (!catToAdd) return;
                      update((d) => { d.categories[catToAdd] = 1; });
                      setCatToAdd('');
                    }}
                  >
                    <Icon name="plus" size={14} />
                    Add category override
                  </button>
                  {catalogMeta.error ? <span className="add-row-note">Catalog categories unavailable: {catalogMeta.error.message}</span> : null}
                </div>
              </section>

              {/* Source rules */}
              <section className="policy-section" aria-labelledby="pol-src-title">
                <div className="policy-section-head">
                  <h3 id="pol-src-title" className="policy-section-title">
                    Source rules
                  </h3>
                  <p className="policy-section-hint">
                    Optional multiplier plus additions, removals and replacements, applied after global and category rules.
                  </p>
                </div>
                {Object.keys(draft.sources).length === 0 ? (
                  <p className="muted-text">No source-specific rules are defined.</p>
                ) : (
                  <div className="stack">
                    {Object.entries(draft.sources).map(([name, rule]) => (
                      <SourceEditor
                        key={name}
                        name={name}
                        rule={rule}
                        protectedSet={protectedSet}
                        onRemove={() => update((d) => { delete d.sources[name]; })}
                        onMutate={(fn) => update((d) => { const target = d.sources[name]; if (target) fn(target); })}
                      />
                    ))}
                  </div>
                )}
                <div className="add-row">
                  <label className="sr-only" htmlFor="pol-new-source">
                    New source id
                  </label>
                  <input
                    id="pol-new-source"
                    className="input input-sm mono"
                    type="text"
                    value={newSource}
                    onChange={(e) => {
                      setNewSource(e.target.value);
                      setNewSourceError(null);
                    }}
                    placeholder="source id (e.g. quest)"
                    autoComplete="off"
                    spellCheck={false}
                    maxLength={64}
                  />
                  <button type="button" className="btn btn-sm" onClick={addSource} disabled={!newSource.trim()}>
                    <Icon name="plus" size={14} />
                    Add source rule
                  </button>
                  {newSourceError ? <span className="add-row-error">{newSourceError}</span> : null}
                </div>
              </section>

              {/* Protected items */}
              <section className="policy-section" aria-labelledby="pol-prot-title">
                <div className="policy-section-head">
                  <h3 id="pol-prot-title" className="policy-section-title">
                    Protected items
                  </h3>
                  <p className="policy-section-hint">Never multiplied or removed by the engine, regardless of other rules.</p>
                </div>
                {draft.protected_item_ids.length === 0 ? (
                  <p className="muted-text">No protected items are configured.</p>
                ) : (
                  <div className="chip-row">
                    {draft.protected_item_ids.map((id) => (
                      <span className="chip chip-protected" key={text(id)}>
                        <Icon name="shield" size={12} />
                        <ItemInlineName id={id} />
                        <button type="button" className="chip-remove" onClick={() => update((d) => { d.protected_item_ids = d.protected_item_ids.filter((x) => text(x) !== text(id)); })} aria-label={`Unprotect item ${text(id)}`}>
                          <Icon name="close" size={12} />
                        </button>
                      </span>
                    ))}
                  </div>
                )}
                <div className="picker-block">
                  <ItemPicker
                    placeholder="Search the catalog to protect an item…"
                    ariaLabel="Search catalog items to protect"
                    excludeIds={draft.protected_item_ids}
                    onPick={(item) => {
                      rememberItems([item]);
                      update((d) => {
                        if (!d.protected_item_ids.some((x) => text(x) === text(item.id))) d.protected_item_ids.push(coerceItemId(item.id));
                      });
                    }}
                  />
                </div>
              </section>

              {/* Limits & versioning */}
              <section className="policy-section" aria-labelledby="pol-limits-title">
                <div className="policy-section-head">
                  <h3 id="pol-limits-title" className="policy-section-title">
                    Limits &amp; versioning
                  </h3>
                  <p className="policy-section-hint">Applying creates a new immutable version. Claimed rewards are never recomputed.</p>
                </div>
                <div className="mult-grid">
                  <Field label="Maximum multiplier" htmlFor="pol-max-mult" hint="Upper bound for any multiplier in this policy. Must be greater than 0 and at most 10000.">
                    <NumberField id="pol-max-mult" value={draft.limits.max_multiplier} onChange={(v) => update((d) => { d.limits.max_multiplier = v ?? 1; })} integer min={1} max={MAX_MULTIPLIER_CEILING} size="sm" />
                  </Field>
                  <div className="panel-inset">
                    <span className="mini-label">Current version</span>
                    <div className="policy-version-row">
                      <span className="policy-version">v{saved.version}</span>
                      <span className="muted-text">saved {fmtDateTime(saved.updated_at_ms)}</span>
                    </div>
                    <p className="fine-print">Next save creates v{saved.version + 1}.</p>
                  </div>
                </div>
                <div className="policy-danger-zone">
                  <div>
                    <span className="mini-label">Danger zone</span>
                    <p className="fine-print">
                      Reset every global, category, source and protected-item rule to the default identity policy. This creates a new saved version and asks for confirmation; claimed rewards are never recomputed.
                    </p>
                  </div>
                  <button
                    type="button"
                    className="btn btn-sm btn-danger-ghost"
                    onClick={() => { setResetError(null); setResetOpen(true); }}
                    disabled={!canEdit}
                    title="Destructive: reset every rule to the default identity policy"
                  >
                    <Icon name="restart" size={14} />
                    Reset to identity…
                  </button>
                </div>
              </section>
            </fieldset>

            <div className="policy-actions-bottom">
              <span className="policy-actions-hint">
                {dirty ? (
                  <>
                    <Icon name="edit" size={13} /> Unsaved draft — not applied
                  </>
                ) : (
                  <>
                    <Icon name="check" size={13} /> Active policy v{saved.version}
                  </>
                )}
              </span>
              <div className="policy-actions-group">
                <button type="button" className="btn btn-sm" onClick={discard} disabled={!dirty || !canEdit}>
                  Discard changes
                </button>
                <button
                  type="button"
                  className="btn btn-sm btn-primary"
                  onClick={openSave}
                  disabled={!dirty || !canEdit || issues.length > 0}
                  title={issues[0] ?? (dirty ? 'Apply this policy' : 'No unsaved changes')}
                >
                  <Icon name="check" size={15} />
                  Save policy…
                </button>
              </div>
            </div>
          </Card>
        </div>

        <div className="stack">
          <div className="sticky-wrap">
            <PreviewPanel saved={saved} draft={draft} dirty={dirty} draftIssues={issues.length} disabled={policyBlocked} />
          </div>
        </div>
      </div>

      <ConfirmDialog
        open={saveOpen}
        eyebrow="Reward policy"
        title={`Apply reward policy v${draft.version + 1}?`}
        confirmWord="APPLY POLICY"
        confirmLabel="Apply policy"
        busy={saving}
        error={saveError}
        onCancel={() => {
          if (!saving) setSaveOpen(false);
        }}
        onConfirm={() => void savePolicy()}
        size="md"
      >
        <div className="stack-sm">
          <InlineAlert tone="gold" compact icon="shield" title="Versioned change">
            Saving creates policy version <strong>v{draft.version + 1}</strong>. Earlier versions stay in immutable history; already-claimed rewards are not
            recalculated.
          </InlineAlert>
          <dl className="kv kv-compact">
            <div className="kv-row">
              <dt>Global multipliers</dt>
              <dd className="mono">
                item ×{fmtMultiplier(draft.global.item_multiplier)} · currency ×{fmtMultiplier(draft.global.currency_multiplier)} · exp ×{fmtMultiplier(draft.global.exp_multiplier)}
              </dd>
            </div>
            <div className="kv-row">
              <dt>Category overrides</dt>
              <dd>{Object.keys(draft.categories).length}</dd>
            </div>
            <div className="kv-row">
              <dt>Source rules</dt>
              <dd>{Object.keys(draft.sources).length}</dd>
            </div>
            <div className="kv-row">
              <dt>Protected items</dt>
              <dd>{draft.protected_item_ids.length}</dd>
            </div>
          </dl>
          <Field label="Reason" htmlFor="policy-reason" required hint="Recorded with the version and in the audit log.">
            <textarea
              id="policy-reason"
              className="textarea"
              rows={3}
              value={reason}
              onChange={(e) => setReason(e.target.value)}
              placeholder="e.g. Double quest item rewards for the weekend event"
            />
          </Field>
        </div>
      </ConfirmDialog>

      <ConfirmDialog
        open={resetOpen}
        eyebrow="Reward policy"
        title="Reset policy to identity defaults?"
        tone="danger"
        confirmWord="RESET POLICY"
        confirmLabel="Reset policy"
        busy={resetting}
        error={resetError}
        onCancel={() => {
          if (!resetting) setResetOpen(false);
        }}
        onConfirm={() => void resetPolicy()}
      >
        <p className="confirm-text">
          Every multiplier returns to the default identity policy: global, category and source rules are cleared, and the built-in protected items are restored.
          The reset is versioned, audited and cannot be undone from the interface.
        </p>
      </ConfirmDialog>
    </>
  );
}

/* ------------------------------------------------------------------ */
/* Source rule editor                                                  */
/* ------------------------------------------------------------------ */

function ItemInlineName({ id }: { id: Id }) {
  const info = useItemName(id);
  return (
    <span className="item-inline">
      <span className="item-inline-name">{info?.name || fallbackItemLabel(id)}</span>
      <span className="mono muted-text small">#{text(id)}</span>
    </span>
  );
}

function SourceEditor({
  name,
  rule,
  protectedSet,
  onRemove,
  onMutate,
}: {
  name: string;
  rule: RewardSourceRule;
  protectedSet: Set<string>;
  onRemove: () => void;
  onMutate: (fn: (rule: RewardSourceRule) => void) => void;
}) {
  const [repFrom, setRepFrom] = useState<CatalogItem | null>(null);
  const [repTo, setRepTo] = useState<CatalogItem | null>(null);
  const [repCount, setRepCount] = useState<number | null>(1);

  const repCountValue = repCount ?? 0;
  const repDuplicate = Boolean(
    repFrom &&
      repTo &&
      rule.replacements.some((r) => text(r.from_item_id) === text(repFrom.id) && text(r.to_item_id) === text(repTo.id)),
  );
  const repIssue = !repFrom || !repTo
    ? 'Pick a source item and a replacement item.'
    : text(repFrom.id) === text(repTo.id)
      ? 'Source and replacement items must differ.'
      : repDuplicate
        ? 'That replacement already exists on this source.'
        : !Number.isInteger(repCountValue) || repCountValue < 1
          ? 'Count must be a whole number of at least 1.'
          : null;

  const hasContent = rule.additions.length > 0 || rule.removals.length > 0 || rule.replacements.length > 0 || rule.multiplier !== null;
  const protectedHint = rule.removals.some((id) => protectedSet.has(text(id)));

  return (
    <div className="source-card">
      <div className="source-head">
        <div className="source-title-wrap">
          <span className="mini-label">Source</span>
          <h4 className="source-title mono">{name}</h4>
          {!hasContent ? <Pill tone="muted">No overrides yet</Pill> : null}
        </div>
        <button type="button" className="btn btn-sm btn-ghost" onClick={onRemove}>
          <Icon name="trash" size={14} />
          Remove source
        </button>
      </div>

      <div className="source-mult">
        <MultiplierEditor
          id={`src-mult-${name}`}
          label="Source multiplier"
          hint="Overrides the global and category multipliers for this source."
          value={rule.multiplier ?? null}
          onChange={(v) => onMutate((r) => { r.multiplier = v; })}
          allowEmpty
          placeholder="no override"
        />
      </div>

      <div className="source-lists">
        {rule.additions.length > 0 ? (
          <div className="source-list-block">
            <span className="mini-label">Additions</span>
            <ul className="source-item-list">
              {rule.additions.map((a, i) => (
                <li className="source-item" key={`${text(a.item_id)}-${i}`}>
                  <ItemInlineName id={a.item_id} />
                  <NumberField
                    size="sm"
                    value={a.count}
                    onChange={(v) => onMutate((r) => { if (r.additions[i]) r.additions[i] = { ...r.additions[i], count: v ?? 1 }; })}
                    integer
                    min={1}
                    max={MAX_ADDITION_COUNT}
                    ariaLabel={`Addition count for item ${text(a.item_id)}`}
                  />
                  <button type="button" className="icon-btn" onClick={() => onMutate((r) => { r.additions.splice(i, 1); })} aria-label={`Remove addition ${text(a.item_id)}`}>
                    <Icon name="close" size={14} />
                  </button>
                </li>
              ))}
            </ul>
          </div>
        ) : null}

        {rule.removals.length > 0 ? (
          <div className="source-list-block">
            <span className="mini-label">Removals</span>
            <div className="chip-row">
              {rule.removals.map((id, i) => (
                <span className={cx('chip', protectedSet.has(text(id)) && 'chip-protected')} key={`${text(id)}-${i}`} title={protectedSet.has(text(id)) ? 'Protected item — the engine will not remove it' : undefined}>
                  {protectedSet.has(text(id)) ? <Icon name="shield" size={12} /> : <Icon name="minus" size={12} />}
                  <ItemInlineName id={id} />
                  <button type="button" className="chip-remove" onClick={() => onMutate((r) => { r.removals.splice(i, 1); })} aria-label={`Remove removal ${text(id)}`}>
                    <Icon name="close" size={12} />
                  </button>
                </span>
              ))}
            </div>
            {protectedHint ? (
              <p className="fine-print">
                <Icon name="shield" size={12} /> A protected item is listed for removal. The engine never removes protected items; the rule is kept but ignored for
                them.
              </p>
            ) : null}
          </div>
        ) : null}

        {rule.replacements.length > 0 ? (
          <div className="source-list-block">
            <span className="mini-label">Replacements</span>
            <ul className="source-item-list">
              {rule.replacements.map((rep, i) => (
                <li className="source-item source-replacement" key={`${text(rep.from_item_id)}>${text(rep.to_item_id)}-${i}`}>
                  <ItemInlineName id={rep.from_item_id} />
                  <span className="replace-arrow" aria-hidden="true">
                    <Icon name="arrowRight" size={14} />
                  </span>
                  <ItemInlineName id={rep.to_item_id} />
                  <NumberField
                    size="sm"
                    value={rep.count}
                    onChange={(v) => onMutate((r) => { if (r.replacements[i]) r.replacements[i] = { ...r.replacements[i], count: v ?? 1 }; })}
                    integer
                    min={1}
                    max={MAX_ADDITION_COUNT}
                    ariaLabel={`Replacement count for item ${text(rep.from_item_id)}`}
                  />
                  <button type="button" className="icon-btn" onClick={() => onMutate((r) => { r.replacements.splice(i, 1); })} aria-label={`Remove replacement ${text(rep.from_item_id)}`}>
                    <Icon name="close" size={14} />
                  </button>
                </li>
              ))}
            </ul>
          </div>
        ) : null}
      </div>

      <details className="add-disclosure">
        <summary>
          <Icon name="plus" size={14} />
          Add additions, removals or replacements
        </summary>
        <div className="add-disclosure-body">
          <div className="add-block">
            <span className="mini-label">Add item to rewards (addition)</span>
            <ItemPicker
              placeholder="Search the catalog to add an addition…"
              ariaLabel={`Search catalog items to add to source ${name}`}
              onPick={(item) => {
                rememberItems([item]);
                onMutate((r) => {
                  const idx = r.additions.findIndex((a) => text(a.item_id) === text(item.id));
                  if (idx >= 0) r.additions[idx] = { ...r.additions[idx], count: r.additions[idx].count + 1 };
                  else r.additions.push({ item_id: coerceItemId(item.id), count: 1 });
                });
              }}
            />
          </div>
          <div className="add-block">
            <span className="mini-label">Remove item from rewards (removal)</span>
            <ItemPicker
              placeholder="Search the catalog to add a removal…"
              ariaLabel={`Search catalog items to remove for source ${name}`}
              excludeIds={rule.removals}
              onPick={(item) => {
                rememberItems([item]);
                onMutate((r) => {
                  if (!r.removals.some((x) => text(x) === text(item.id))) r.removals.push(coerceItemId(item.id));
                });
              }}
            />
          </div>
          <div className="add-block add-block-wide">
            <span className="mini-label">Replace one item with another</span>
            <div className="replace-builder">
              <div className="replace-pick">
                {repFrom ? (
                  <span className="picked-mini">
                    <ItemIcon item={repFrom} size="xs" />
                    <span className="grow">{repFrom.name || `Item #${text(repFrom.id)}`}</span>
                    <button type="button" className="icon-btn" onClick={() => setRepFrom(null)} aria-label="Clear source item">
                      <Icon name="close" size={13} />
                    </button>
                  </span>
                ) : (
                  <ItemPicker placeholder="From item…" ariaLabel={`Search source item to replace for ${name}`} onPick={(item) => { rememberItems([item]); setRepFrom(item); }} />
                )}
              </div>
              <span className="replace-arrow" aria-hidden="true">
                <Icon name="arrowRight" size={15} />
              </span>
              <div className="replace-pick">
                {repTo ? (
                  <span className="picked-mini">
                    <ItemIcon item={repTo} size="xs" />
                    <span className="grow">{repTo.name || `Item #${text(repTo.id)}`}</span>
                    <button type="button" className="icon-btn" onClick={() => setRepTo(null)} aria-label="Clear replacement item">
                      <Icon name="close" size={13} />
                    </button>
                  </span>
                ) : (
                  <ItemPicker placeholder="To item…" ariaLabel={`Search replacement item for ${name}`} onPick={(item) => { rememberItems([item]); setRepTo(item); }} />
                )}
              </div>
              <NumberField size="sm" value={repCount} onChange={setRepCount} integer min={1} max={MAX_ADDITION_COUNT} ariaLabel="Replacement count" />
              <button
                type="button"
                className="btn btn-sm"
                disabled={Boolean(repIssue)}
                title={repIssue ?? 'Add replacement'}
                onClick={() => {
                  if (repIssue || !repFrom || !repTo) return;
                  onMutate((r) => {
                    r.replacements.push({ from_item_id: coerceItemId(repFrom.id), to_item_id: coerceItemId(repTo.id), count: repCountValue });
                  });
                  setRepFrom(null);
                  setRepTo(null);
                  setRepCount(1);
                }}
              >
                Add
              </button>
            </div>
            {repFrom || repTo ? <p className={cx('fine-print', repIssue && 'fine-warn')}>{repIssue ?? 'Ready to add: the source item is replaced by the target item at the given count.'}</p> : null}
          </div>
        </div>
      </details>
    </div>
  );
}

/* ================================================================== */
/* Live preview panel                                                  */
/* ================================================================== */

interface BaseRow {
  key: number;
  item: CatalogItem | null;
  count: number | null;
}

type EvaluatedPolicy = 'draft' | 'saved' | null;

interface PreviewOutcome {
  data: RewardPreview;
  evaluated: EvaluatedPolicy;
  savedPolicyVersion: number;
}

function PreviewPanel({
  saved,
  draft,
  dirty,
  draftIssues,
  disabled,
}: {
  saved: RewardPolicy;
  draft: RewardPolicy;
  dirty: boolean;
  draftIssues: number;
  disabled?: boolean;
}) {
  const [source, setSource] = useState('');
  const [category, setCategory] = useState('');
  const [rows, setRows] = useState<BaseRow[]>([{ key: 1, item: null, count: 1 }]);
  const rowSeq = useRef(1);

  const [outcome, setOutcome] = useState<PreviewOutcome | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const [loading, setLoading] = useState(false);
  const seq = useRef(0);

  const sourceOptions = useMemo(
    () => Array.from(new Set([...Object.keys(saved.sources), ...Object.keys(draft.sources)])).sort(),
    [saved.sources, draft.sources],
  );
  const categoryOptions = useMemo(
    () => Array.from(new Set([...Object.keys(saved.categories), ...Object.keys(draft.categories)])).sort(),
    [saved.categories, draft.categories],
  );

  const validRows = rows.filter((r): r is BaseRow & { item: CatalogItem; count: number } => Boolean(r.item && Number.isInteger(r.count ?? 0) && (r.count ?? 0) >= 1));
  const rowsIssue = rows.length === 0
    ? 'Add at least one base reward to run the preview.'
    : rows.some((r) => !r.item)
      ? 'Choose an item for every base reward row, or remove empty rows.'
      : rows.some((r) => !Number.isInteger(r.count ?? 0) || (r.count ?? 0) < 1)
      ? 'Every base reward count must be a whole number of at least 1.'
      : null;

  // Any change to the draft, the saved policy, the inputs or the dirty flag re-runs the
  // deterministic server preview. When the draft differs from the saved policy the full
  // draft is sent as `policy` and evaluated non-mutating; otherwise the active policy is used.
  const requestKey = JSON.stringify({
    savedVersion: saved.version,
    source: source.trim(),
    category,
    base: validRows.map((r) => ({ item_id: text(r.item.id), count: r.count })),
    draft: dirty ? draft : null,
  });
  const debouncedKey = useDebounced(requestKey, 520);

  useEffect(() => {
    let parsed: {
      savedVersion: number;
      source: string;
      category: string;
      base: { item_id: string; count: number }[];
      draft: RewardPolicy | null;
    };
    try {
      parsed = JSON.parse(debouncedKey) as typeof parsed;
    } catch {
      return;
    }
    if (disabled) return;
    if (draftIssues > 0) {
      setLoading(false);
      return;
    }
    if (!parsed.source || parsed.base.length === 0) return;
    const mySeq = ++seq.current;
    setLoading(true);
    setError(null);
    const body: Record<string, unknown> = {
      source: parsed.source,
      category: parsed.category,
      base_rewards: parsed.base.map((b) => ({ item_id: coerceItemId(b.item_id), count: b.count })),
    };
    if (parsed.draft) body.policy = parsed.draft;
    api<unknown>('/api/rewards/preview', { method: 'POST', body })
      .then((raw) => {
        if (mySeq !== seq.current) return;
        const data = normalizeRewardPreview(raw);
        const rawObj = raw && typeof raw === 'object' ? (raw as { evaluated_policy?: unknown; saved_policy_version?: unknown }) : null;
        const reported = rawObj?.evaluated_policy;
        const evaluated: EvaluatedPolicy = reported === 'draft' ? 'draft' : reported === 'saved' ? 'saved' : parsed.draft ? null : 'saved';
        const savedPolicyVersion =
          typeof rawObj?.saved_policy_version === 'number' && Number.isFinite(rawObj.saved_policy_version)
            ? rawObj.saved_policy_version
            : parsed.savedVersion;
        setOutcome({ data, evaluated, savedPolicyVersion });
        setLoading(false);
      })
      .catch((err: unknown) => {
        if (mySeq !== seq.current) return;
        setError(toApiError(err));
        setOutcome(null);
        setLoading(false);
      });
  }, [debouncedKey, disabled, draftIssues]);

  const result = outcome?.data ?? null;
  const evaluated = outcome?.evaluated ?? null;
  const savedAtEval = outcome?.savedPolicyVersion ?? saved.version;

  const previewIds = useMemo<Id[]>(() => {
    if (!result) return [];
    const ids: Id[] = [];
    for (const x of result.original) ids.push(x.item_id);
    for (const x of result.per_item) ids.push(x.item_id);
    for (const x of result.additions) ids.push(x.item_id);
    for (const x of result.removals) ids.push(x);
    for (const x of result.replacements) {
      ids.push(x.from_item_id);
      ids.push(x.to_item_id);
    }
    for (const x of result.final) ids.push(x.item_id);
    return ids;
  }, [result]);
  const names = useItemNames(previewIds);
  const nameOf = (id: Id): string => names[text(id)]?.name || fallbackItemLabel(id);

  const addRow = () => {
    rowSeq.current += 1;
    setRows((prev) => [...prev, { key: rowSeq.current, item: null, count: 1 }]);
  };
  const removeRow = (key: number) => {
    if (rows.length === 1) {
      setRows((prev) => prev.map((r) => (r.key === key ? { ...r, item: null, count: 1 } : r)));
      return;
    }
    setRows((prev) => prev.filter((r) => r.key !== key));
  };
  const setRow = (key: number, patch: Partial<BaseRow>) => setRows((prev) => prev.map((r) => (r.key === key ? { ...r, ...patch } : r)));
  const clearPreview = () => {
    setSource('');
    setCategory('');
    rowSeq.current = 1;
    setRows([{ key: 1, item: null, count: 1 }]);
    setOutcome(null);
    setError(null);
    seq.current += 1;
    setLoading(false);
  };

  const staleSaved = outcome !== null && saved.version !== savedAtEval;
  const hasPreviewInput = source.trim() !== '' || category !== '' || rows.some((r) => r.item !== null) || outcome !== null || error !== null;

  if (disabled) {
    return (
      <Card title="Policy preview">
        <InlineAlert tone="warn" icon="ban" compact title="Preview unavailable">
          The backend reports the reward policy capability as unavailable, so preview is disabled.
        </InlineAlert>
      </Card>
    );
  }

  return (
    <Card
      title="Policy preview"
      className="wfm-preview-card"
      actions={
        loading ? (
          <span className="meta-stamp">
            <span className="spinner spinner-inline" aria-hidden="true" /> running…
          </span>
        ) : result ? (
          <Pill tone={evaluated === 'draft' ? 'warn' : 'muted'} mono icon={evaluated === 'draft' ? 'edit' : 'check'}>
            {evaluated === 'draft' ? 'draft' : `v${result.policy_version}`}
          </Pill>
        ) : null
      }
    >
      <div className="stack-sm">
        <p className="wfm-preview-lead">
          {dirty
            ? `Read-only check of the unsaved draft. Active policy remains v${saved.version}; nothing is saved or activated here.`
            : `Read-only check against the active policy v${saved.version}; nothing is saved or granted.`}
        </p>

        <div className="grid grid-2">
          <Field label="Reward source" htmlFor="preview-source">
            <input
              id="preview-source"
              className="input mono"
              type="text"
              list="preview-sources"
              value={source}
              onChange={(e) => setSource(e.target.value)}
              placeholder="e.g. quest"
              autoComplete="off"
              spellCheck={false}
            />
            <datalist id="preview-sources">
              {sourceOptions.map((s) => (
                <option key={s} value={s} />
              ))}
            </datalist>
          </Field>
          <Field label="Category (optional)" htmlFor="preview-category">
            <select id="preview-category" className="select" value={category} onChange={(e) => setCategory(e.target.value)}>
              <option value="">No category</option>
              {categoryOptions.map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
              {category && !categoryOptions.includes(category) ? <option value={category}>{category}</option> : null}
            </select>
          </Field>
        </div>

        <div>
          <div className="field-label">
            Base rewards <span className="field-count">{rows.length}</span>
          </div>
          <ul className="base-reward-list">
            {rows.map((row) => (
              <li className="base-reward-row" key={row.key}>
                {row.item ? (
                  <span className="picked-mini grow">
                    <ItemIcon item={row.item} size="xs" />
                    <span className="grow">
                      {row.item.name || `Item #${text(row.item.id)}`}
                      <span className="mono muted-text small"> #{text(row.item.id)}</span>
                    </span>
                    <button type="button" className="icon-btn" onClick={() => setRow(row.key, { item: null })} aria-label="Change base reward item">
                      <Icon name="close" size={13} />
                    </button>
                  </span>
                ) : (
                  <div className="grow">
                    <ItemPicker
                      placeholder="Search the catalog for a base reward…"
                      ariaLabel="Search catalog items for the base rewards"
                      onPick={(item) => {
                        rememberItems([item]);
                        setRow(row.key, { item });
                      }}
                    />
                  </div>
                )}
                <NumberField
                  size="sm"
                  value={row.count}
                  onChange={(v) => setRow(row.key, { count: v })}
                  integer
                  min={1}
                  max={MAX_BASE_REWARD_COUNT}
                  ariaLabel="Base reward count"
                />
                <button type="button" className="icon-btn" onClick={() => removeRow(row.key)} aria-label="Remove base reward row">
                  <Icon name="trash" size={14} />
                </button>
              </li>
            ))}
          </ul>
          <div className="base-reward-actions">
            <button type="button" className="btn btn-sm" onClick={addRow}>
              <Icon name="plus" size={14} />
              Add base reward
            </button>
            {hasPreviewInput ? (
              <button type="button" className="btn btn-sm btn-ghost" onClick={clearPreview}>
                Clear preview
              </button>
            ) : null}
          </div>
        </div>

        {(source.trim() !== '' || rows.some((r) => r.item !== null)) && rowsIssue ? (
          <p className="fine-print fine-warn">{rowsIssue}</p>
        ) : null}
        {!source.trim() ? <p className="fine-print">Enter a reward source to run the preview.</p> : null}

        {draftIssues > 0 ? (
          <InlineAlert tone="warn" compact icon="alertTriangle" title={`${draftIssues} draft validation issue${draftIssues === 1 ? '' : 's'}`}>
            Resolve the issues listed in the policy editor to preview the draft.
            {outcome ? ' Showing the last successful evaluation.' : ''}
          </InlineAlert>
        ) : null}

        {error ? <ErrorState compact error={error} title="Preview failed" /> : null}

        {!error && !result && !loading && draftIssues === 0 && !rowsIssue && source.trim() !== '' ? (
          <EmptyState compact icon="sliders" title="No preview yet" hint="Add at least one base reward to see the calculation." />
        ) : null}

        {result && outcome ? (
          <div className="stack-sm preview-result">
            {staleSaved ? (
              <InlineAlert tone="warn" compact icon="alertTriangle">
                The active saved policy is now v{saved.version}, while this result was checked against saved v{savedAtEval}. The preview refreshes
                automatically.
              </InlineAlert>
            ) : null}

            <div className={cx('wfm-eval-bar', evaluated === 'draft' && 'is-draft')}>
              <span className={cx('wfm-eval-tag', evaluated === 'draft' && 'is-draft')}>
                <Icon name={evaluated === 'draft' ? 'edit' : evaluated === 'saved' ? 'check' : 'info'} size={13} />
                {evaluated === 'draft'
                  ? 'Evaluated with unsaved draft'
                  : evaluated === 'saved'
                    ? `Evaluated with active policy v${result.policy_version}`
                    : `Evaluated policy v${result.policy_version}`}
              </span>
              <span className="wfm-eval-meta">
                Active saved <span className="mono">v{savedAtEval}</span>
                {evaluated !== 'draft' ? <> · Policy version <span className="mono">v{result.policy_version}</span></> : null}
                {evaluated === null ? ' · Draft evaluation not confirmed by the server' : null}
              </span>
            </div>

            <div className="wfm-stats">
              <div className="wfm-stat">
                <span className="mini-label">Original reward</span>
                <span className="wfm-stat-num">
                  {fmtNumber(result.original.length, true)}
                  <small> item{result.original.length === 1 ? '' : 's'}</small>
                </span>
                <span className="wfm-stat-sub">As authored</span>
              </div>
              <div className="wfm-stat">
                <span className="mini-label">Effective multiplier</span>
                <span className="wfm-stat-num">×{fmtMultiplier(result.effective_multiplier)}</span>
                <span className="wfm-stat-sub">Applied by the engine</span>
              </div>
              <div className="wfm-stat is-accent">
                <span className="mini-label">Calculated reward</span>
                <span className="wfm-stat-num">
                  {fmtNumber(result.final.length, true)}
                  <small> item{result.final.length === 1 ? '' : 's'}</small>
                </span>
                <span className="wfm-stat-sub">Final result</span>
              </div>
            </div>

            {result.warnings.length > 0 ? (
              <InlineAlert tone="warn" compact icon="alertTriangle" title={`${result.warnings.length} validation warning${result.warnings.length === 1 ? '' : 's'}`}>
                <ul className="plain-list">
                  {result.warnings.map((w, i) => (
                    <li key={i}>{w}</li>
                  ))}
                </ul>
              </InlineAlert>
            ) : null}

            <div className="wfm-calc">
              <div className="wfm-calc-head">
                <span className="mini-label">Per-item calculation</span>
                <span className="wfm-calc-legend">
                  <span>Original</span>
                  <Icon name="arrowRight" size={12} />
                  <span>Calculated</span>
                </span>
              </div>
              {result.per_item.length === 0 ? (
                <p className="muted-text small">No per-item breakdown was returned.</p>
              ) : (
                <ul className="wfm-calc-list">
                  {result.per_item.map((p, i) => {
                    const info = names[text(p.item_id)];
                    const isProtected = p.protected || draft.protected_item_ids.some((x) => text(x) === text(p.item_id));
                    const changed = p.original_count !== p.final_count;
                    return (
                      <li className={cx('wfm-calc-row', isProtected && 'is-protected')} key={`${text(p.item_id)}-${i}`}>
                        <ItemIcon
                          item={{ id: p.item_id, name: nameOf(p.item_id), category: info?.category ?? null, rarity: info?.rarity ?? null }}
                          size="sm"
                        />
                        <div className="wfm-calc-main">
                          <div className="wfm-calc-name-row">
                            <span className="wfm-calc-name">{nameOf(p.item_id)}</span>
                            {isProtected ? (
                              <Pill tone="gold" icon="shield">
                                Protected
                              </Pill>
                            ) : null}
                            {info?.rarity !== null && info?.rarity !== undefined ? <RarityPill rarity={info.rarity} /> : null}
                          </div>
                          <div className="wfm-calc-meta">
                            <span className="mono">#{text(p.item_id)}</span>
                            {info?.category ? (
                              <>
                                <span className="sep">·</span>
                                <span>{info.category.replace(/_/g, ' ')}</span>
                              </>
                            ) : null}
                            {typeof p.action === 'string' && p.action ? (
                              <>
                                <span className="sep">·</span>
                                <span>{p.action}</span>
                              </>
                            ) : p.action !== null && p.action !== undefined && p.action !== '' ? (
                              <>
                                <span className="sep">·</span>
                                <DataValue value={p.action} />
                              </>
                            ) : null}
                          </div>
                        </div>
                        <div className="wfm-calc-strip" aria-label={`Original ${p.original_count}, calculated ${p.final_count}`}>
                          <span className="wfm-calc-from mono">{fmtNumber(p.original_count, true)}</span>
                          <Icon name="arrowRight" size={13} />
                          <span className={cx('wfm-calc-to mono', changed && 'is-changed')}>×{fmtNumber(p.final_count, true)}</span>
                        </div>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>

            <div className="preview-lists">
              <div>
                <span className="mini-label">Additions</span>
                {result.additions.length === 0 ? (
                  <p className="muted-text small">None</p>
                ) : (
                  <ul className="mini-list">
                    {result.additions.map((a, i) => (
                      <li key={i}>
                        <span className="plus">+</span> {nameOf(a.item_id)} <span className="mono">×{fmtNumber(a.count, true)}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
              <div>
                <span className="mini-label">Removals</span>
                {result.removals.length === 0 ? (
                  <p className="muted-text small">None</p>
                ) : (
                  <ul className="mini-list">
                    {result.removals.map((id, i) => (
                      <li key={i}>
                        <span className="minus">−</span> {nameOf(id)} <span className="mono muted-text">#{text(id)}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
              <div>
                <span className="mini-label">Replacements</span>
                {result.replacements.length === 0 ? (
                  <p className="muted-text small">None</p>
                ) : (
                  <ul className="mini-list">
                    {result.replacements.map((r, i) => (
                      <li key={i}>
                        {nameOf(r.from_item_id)} <Icon name="arrowRight" size={12} /> {nameOf(r.to_item_id)} <span className="mono">×{fmtNumber(r.count, true)}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </div>

            <div className="wfm-final">
              <span className="mini-label">Calculated reward (final)</span>
              {result.final.length === 0 ? (
                <p className="muted-text small">Nothing would be granted.</p>
              ) : (
                <ul className="wfm-final-list">
                  {result.final.map((f, i) => (
                    <li key={i}>
                      <span className="wfm-final-name">{nameOf(f.item_id)}</span>
                      <span className="wfm-final-qty mono">×{fmtNumber(f.count, true)}</span>
                    </li>
                  ))}
                </ul>
              )}
            </div>

            <p className="fine-print">
              Preview is read-only — nothing is granted or saved. Item records live in the{' '}
              <a className="text-link" href={routeHref('catalog')}>
                Game Catalog
              </a>
              .
            </p>
          </div>
        ) : null}
      </div>
    </Card>
  );
}

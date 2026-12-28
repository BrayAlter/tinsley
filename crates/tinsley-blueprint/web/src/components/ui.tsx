// Shared UI primitives for BLUEPRINT. Pure presentation — no data fetching here.

import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Icon } from './Icons';
import type { IconName } from './Icons';
import { ApiError } from '../api';
import { errorText, cx } from '../format';
import type { Tone } from '../format';
import { copyText } from '../hooks';
import { environmentKind, environmentShortLabel, featureBlocks, findCapability, roleLabel, roleTone, useEnvironmentOrNull, useSession } from '../session';
import { FALLBACK_ENVIRONMENT } from '../types';
import type { EnvironmentInfo, FeatureStatus, Role } from '../types';

/* ------------------------------------------------------------------ */
/* Layout                                                              */
/* ------------------------------------------------------------------ */

/**
 * Eyebrows that only repeat a single domain word ("Operations", "World")
 * are decorative kickers and are not rendered. Rich nodes (breadcrumbs) and
 * identifiers containing "·" or "/" are kept as quiet context.
 */
function hasContextEyebrow(eyebrow: ReactNode): boolean {
  if (eyebrow === null || eyebrow === undefined || typeof eyebrow === 'boolean') return false;
  if (typeof eyebrow === 'string') return /[·/]/.test(eyebrow);
  if (typeof eyebrow === 'number') return false;
  return true;
}

export function PageHeader({
  eyebrow,
  title,
  description,
  actions,
  meta,
}: {
  eyebrow?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  meta?: ReactNode;
}) {
  return (
    <header className="page-head">
      <div className="page-head-main">
        {hasContextEyebrow(eyebrow) ? <div className="page-crumb">{eyebrow}</div> : null}
        <h1 className="page-title">{title}</h1>
        {description ? <p className="page-desc">{description}</p> : null}
        {meta ? <div className="page-meta">{meta}</div> : null}
      </div>
      {actions ? <div className="page-actions">{actions}</div> : null}
    </header>
  );
}

export function Card({
  title,
  eyebrow,
  actions,
  children,
  className,
  flush,
  id,
}: {
  title?: ReactNode;
  eyebrow?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
  flush?: boolean;
  id?: string;
}) {
  const hasHead = Boolean(title || eyebrow || actions);
  return (
    <section className={cx('card', className)} id={id}>
      {hasHead ? (
        <header className="card-head">
          <div className="card-head-text">
            {title ? <h2 className="card-title">{title}</h2> : null}
            {eyebrow ? <div className="card-eyebrow">{eyebrow}</div> : null}
          </div>
          {actions ? <div className="card-actions">{actions}</div> : null}
        </header>
      ) : null}
      <div className={cx('card-body', flush && 'card-body-flush')}>{children}</div>
    </section>
  );
}

/* ------------------------------------------------------------------ */
/* Environment indicator                                               */
/* ------------------------------------------------------------------ */

/**
 * Persistent deployment-environment chip. Reads the session environment unless
 * one is passed explicitly; never infers from ports or hostnames.
 */
export function EnvironmentBadge({
  environment,
  compact,
  className,
  showScope,
}: {
  environment?: EnvironmentInfo | null;
  compact?: boolean;
  className?: string;
  showScope?: boolean;
}) {
  const sessionEnv = useEnvironmentOrNull();
  const env = environment ?? sessionEnv ?? FALLBACK_ENVIRONMENT;
  const kind = environmentKind(env);
  const live = kind === 'live';
  const label = env.label || FALLBACK_ENVIRONMENT.label;
  const showLiveTag = live && !/^live\b/i.test(label);
  const unknown = !live && /unknown/i.test(label);
  const title = env.description ? `${label} — ${env.description}` : label;
  return (
    <span className={cx('env-badge', `env-${kind}`, unknown && 'is-unknown', compact && 'is-compact', className)} data-env={kind} title={title}>
      <span className="env-badge-glyph" aria-hidden="true">
        {live ? <span className="env-live-dot" /> : <Icon name={kind === 'staging' ? 'alertTriangle' : 'shield'} size={13} />}
      </span>
      {showScope ? <span className="env-badge-scope">Environment</span> : null}
      {showLiveTag ? <span className="env-badge-live">Live</span> : null}
      <span className="env-badge-label">{label}</span>
      <span className="env-badge-short">{environmentShortLabel(env)}</span>
    </span>
  );
}

export function SubHead({ title, hint, actions }: { title: ReactNode; hint?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="subhead">
      <div>
        <h3 className="subhead-title">{title}</h3>
        {hint ? <p className="subhead-hint">{hint}</p> : null}
      </div>
      {actions ? <div className="subhead-actions">{actions}</div> : null}
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Pills, badges                                                       */
/* ------------------------------------------------------------------ */

export function Pill({
  tone = 'muted',
  children,
  dot,
  icon,
  mono,
  title,
  className,
}: {
  tone?: Tone;
  children: ReactNode;
  dot?: boolean;
  icon?: IconName;
  mono?: boolean;
  title?: string;
  className?: string;
}) {
  return (
    <span className={cx('pill', `pill-${tone}`, mono && 'mono', className)} title={title}>
      {dot ? <span className="pill-dot" aria-hidden="true" /> : null}
      {icon ? <Icon name={icon} size={12} strokeWidth={2} /> : null}
      <span className="pill-text">{children}</span>
    </span>
  );
}

export function RolePill({ role }: { role: Role | string }) {
  return (
    <Pill tone={roleTone(role)} className="role-pill">
      {roleLabel(role)}
    </Pill>
  );
}

const FEATURE_TONE: Record<FeatureStatus, Tone> = {
  implemented: 'ok',
  partial: 'warn',
  unavailable: 'muted',
  evidence_blocked: 'violet',
};

const FEATURE_LABEL: Record<FeatureStatus, string> = {
  implemented: 'Implemented',
  partial: 'Partial',
  unavailable: 'Unavailable',
  evidence_blocked: 'Evidence blocked',
};

export function FeaturePill({ status }: { status: FeatureStatus }) {
  return (
    <Pill tone={FEATURE_TONE[status]} dot>
      {FEATURE_LABEL[status]}
    </Pill>
  );
}

/* ------------------------------------------------------------------ */
/* Loading / empty / error states                                      */
/* ------------------------------------------------------------------ */

export function Spinner({ label, size = 16 }: { label?: string; size?: number }) {
  return (
    <span className="spinner-wrap" role="status" aria-live="polite">
      <span className="spinner" aria-hidden="true" data-size={size > 20 ? 'lg' : 'sm'} />
      <span className="sr-only">{label ?? 'Loading'}</span>
    </span>
  );
}

export function LoadingBlock({ label = 'Loading…' }: { label?: string }) {
  return (
    <div className="loading-block">
      <Spinner label={label} />
      <span>{label}</span>
    </div>
  );
}

export function Skeleton({ className }: { className?: string }) {
  return <span className={cx('skeleton', className)} aria-hidden="true" />;
}

export function SkeletonRows({ rows = 5 }: { rows?: number }) {
  return (
    <div className="skeleton-rows" aria-hidden="true">
      {Array.from({ length: rows }, (_, i) => (
        <div className="skeleton-row" key={i}>
          <Skeleton className="sk-w-40" />
          <Skeleton className="sk-w-20" />
          <Skeleton className="sk-w-25" />
          <Skeleton className="sk-w-15" />
        </div>
      ))}
    </div>
  );
}

export function EmptyState({
  icon = 'package',
  title,
  hint,
  action,
  compact,
}: {
  icon?: IconName;
  title: ReactNode;
  hint?: ReactNode;
  action?: ReactNode;
  compact?: boolean;
}) {
  return (
    <div className={cx('empty-state', compact && 'is-compact')}>
      <div className="empty-icon" aria-hidden="true">
        <Icon name={icon} size={22} />
      </div>
      <div className="empty-title">{title}</div>
      {hint ? <div className="empty-hint">{hint}</div> : null}
      {action ? <div className="empty-action">{action}</div> : null}
    </div>
  );
}

export function ErrorState({
  error,
  onRetry,
  title,
  compact,
}: {
  error: unknown;
  onRetry?: () => void;
  title?: string;
  compact?: boolean;
}) {
  const apiErr = error instanceof ApiError ? error : null;
  const message = errorText(error);
  const heading = title ?? (apiErr && apiErr.status === 403 ? 'You do not have access to this data' : 'Could not load this data');
  return (
    <div className={cx('alert', 'alert-danger', compact && 'is-compact')} role="alert">
      <span className="alert-icon">
        <Icon name="alertCircle" size={18} />
      </span>
      <div className="alert-body">
        <div className="alert-title">{heading}</div>
        <div className="alert-text">{message}</div>
        {(apiErr && (apiErr.code || apiErr.status)) ? (
          <div className="alert-meta mono">
            {apiErr.status ? `HTTP ${apiErr.status}` : null}
            {apiErr.status && apiErr.code ? ' · ' : null}
            {apiErr.code || null}
          </div>
        ) : null}
      </div>
      {onRetry ? (
        <button type="button" className="btn btn-sm" onClick={onRetry}>
          <Icon name="refresh" size={14} />
          Retry
        </button>
      ) : null}
    </div>
  );
}

export function InlineAlert({
  tone = 'info',
  title,
  children,
  icon,
  actions,
  compact,
}: {
  tone?: Exclude<Tone, 'gold' | 'violet'> | 'gold';
  title?: ReactNode;
  children?: ReactNode;
  icon?: IconName;
  actions?: ReactNode;
  compact?: boolean;
}) {
  const defaultIcon: IconName = tone === 'danger' ? 'alertCircle' : tone === 'warn' ? 'alertTriangle' : tone === 'ok' ? 'check' : tone === 'gold' ? 'key' : 'info';
  return (
    <div className={cx('alert', `alert-${tone}`, compact && 'is-compact')} role={tone === 'danger' ? 'alert' : undefined}>
      <span className="alert-icon">
        <Icon name={icon ?? defaultIcon} size={17} />
      </span>
      <div className="alert-body">
        {title ? <div className="alert-title">{title}</div> : null}
        {children ? <div className="alert-text">{children}</div> : null}
      </div>
      {actions ? <div className="alert-actions">{actions}</div> : null}
    </div>
  );
}

export function AccessNotice({ required, children }: { required: string; children?: ReactNode }) {
  return (
    <div className="access-notice">
      <div className="access-icon" aria-hidden="true">
        <Icon name="lock" size={22} />
      </div>
      <div>
        <h2 className="access-title">Requires {required}</h2>
        <p className="access-text">
          {children ?? 'Your current role does not grant access to this view. Ask an owner or admin if you need it.'}
        </p>
      </div>
    </div>
  );
}

/**
 * Surfaces a capability note (and disabled-state guidance) for a page/feature
 * when the backend reports it as partial, unavailable or evidence-blocked.
 * Renders nothing for implemented capabilities or an unloaded capability list.
 */
export function CapabilityNotice({ id, compact = true }: { id: string; compact?: boolean }) {
  const { features, capabilitiesLoaded } = useSession();
  if (!capabilitiesLoaded) return null;
  const feature = findCapability(features, id);
  if (!feature || feature.status === 'implemented') return null;
  const blocked = featureBlocks(feature);
  const blockers = feature.diagnostics?.blockers ?? [];
  return (
    <InlineAlert
      tone={blocked ? 'warn' : 'gold'}
      icon={blocked ? 'ban' : 'info'}
      compact={compact}
      title={`${feature.label || feature.id} — ${feature.status.replace('_', ' ')}`}
    >
      {feature.note || (blocked ? 'This capability is unavailable in this build.' : 'This capability is partially implemented.')}
      {blockers.length > 0 ? (
        <details className="cap-notice-details">
          <summary>Why this is limited</summary>
          <ul className="cap-notice-blockers">
            {blockers.map((b, i) => (
              <li key={i}>{b}</li>
            ))}
          </ul>
        </details>
      ) : null}
    </InlineAlert>
  );
}

/* ------------------------------------------------------------------ */
/* Tabs & segmented controls                                           */
/* ------------------------------------------------------------------ */

export function Segmented<T extends string>({
  options,
  value,
  onChange,
  ariaLabel,
  disabled,
}: {
  options: { value: T; label: ReactNode; icon?: IconName; title?: string }[];
  value: T;
  onChange: (value: T) => void;
  ariaLabel: string;
  disabled?: boolean;
}) {
  return (
    <div className="segmented" role="group" aria-label={ariaLabel}>
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          className={cx('segmented-btn', o.value === value && 'is-active')}
          aria-pressed={o.value === value}
          onClick={() => onChange(o.value)}
          disabled={disabled}
          title={o.title}
        >
          {o.icon ? <Icon name={o.icon} size={14} /> : null}
          <span>{o.label}</span>
        </button>
      ))}
    </div>
  );
}

export function Tabs<T extends string>({
  tabs,
  value,
  onChange,
  ariaLabel,
}: {
  tabs: { value: T; label: string; count?: number }[];
  value: T;
  onChange: (value: T) => void;
  ariaLabel: string;
}) {
  return (
    <div className="tabs" role="tablist" aria-label={ariaLabel}>
      {tabs.map((t) => (
        <button
          key={t.value}
          type="button"
          role="tab"
          aria-selected={t.value === value}
          className={cx('tab', t.value === value && 'is-active')}
          onClick={() => onChange(t.value)}
        >
          {t.label}
          {typeof t.count === 'number' ? <span className="tab-count">{t.count}</span> : null}
        </button>
      ))}
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Pagination                                                          */
/* ------------------------------------------------------------------ */

export function Pagination({
  offset,
  limit,
  total,
  onOffset,
  onLimit,
  limits = [10, 25, 50, 100],
  busy,
}: {
  offset: number;
  limit: number;
  total: number;
  onOffset: (value: number) => void;
  onLimit?: (value: number) => void;
  limits?: number[];
  busy?: boolean;
}) {
  const from = total === 0 ? 0 : Math.min(offset + 1, total);
  const to = Math.min(offset + limit, total);
  const page = Math.floor(offset / limit) + 1;
  const pages = Math.max(1, Math.ceil(total / limit));
  return (
    <div className="pagination">
      <div className="pagination-info">
        Showing <strong>{from}–{to}</strong> of <strong>{total}</strong>
      </div>
      <div className="pagination-controls">
        {onLimit ? (
          <label className="pagination-size">
            <span className="sr-only">Rows per page</span>
            <select className="select select-sm" value={limit} onChange={(e) => onLimit(Number(e.target.value))} disabled={busy}>
              {limits.map((l) => (
                <option key={l} value={l}>
                  {l} / page
                </option>
              ))}
            </select>
          </label>
        ) : null}
        <button
          type="button"
          className="btn btn-sm btn-ghost btn-icon"
          onClick={() => onOffset(Math.max(0, offset - limit))}
          disabled={busy || offset <= 0}
          aria-label="Previous page"
        >
          <Icon name="chevronLeft" size={16} />
        </button>
        <span className="pagination-page">
          Page {page} of {pages}
        </span>
        <button
          type="button"
          className="btn btn-sm btn-ghost btn-icon"
          onClick={() => onOffset(offset + limit)}
          disabled={busy || offset + limit >= total}
          aria-label="Next page"
        >
          <Icon name="chevronRight" size={16} />
        </button>
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Stat card                                                           */
/* ------------------------------------------------------------------ */

export function StatCard({
  label,
  value,
  sub,
  icon,
  unavailable,
  unavailableNote,
}: {
  label: ReactNode;
  value?: ReactNode;
  sub?: ReactNode;
  icon?: IconName;
  unavailable?: boolean;
  unavailableNote?: string;
}) {
  return (
    <div className={cx('stat-card', unavailable && 'is-unavailable')}>
      <div className="stat-top">
        <span className="eyebrow">{label}</span>
        {icon ? (
          <span className="stat-icon">
            <Icon name={icon} size={17} />
          </span>
        ) : null}
      </div>
      {unavailable ? (
        <>
          <div className="stat-unavailable">Unavailable</div>
          <div className="stat-sub">{unavailableNote ?? 'This metric is not exposed in the current environment.'}</div>
        </>
      ) : (
        <>
          <div className="stat-value">{value}</div>
          {sub ? <div className="stat-sub">{sub}</div> : null}
        </>
      )}
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Form field wrapper                                                  */
/* ------------------------------------------------------------------ */

export function Field({
  label,
  htmlFor,
  hint,
  error,
  required,
  children,
  className,
}: {
  label: ReactNode;
  htmlFor?: string;
  hint?: ReactNode;
  error?: ReactNode;
  required?: boolean;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cx('field', error ? 'has-error' : null, className)}>
      <label className="field-label" htmlFor={htmlFor}>
        {label}
        {required ? (
          <span className="field-req" aria-hidden="true">
            {' '}
            *
          </span>
        ) : null}
      </label>
      {children}
      {error ? (
        <div className="field-error" role="alert">
          {error}
        </div>
      ) : hint ? (
        <div className="field-hint">{hint}</div>
      ) : null}
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Copy button                                                         */
/* ------------------------------------------------------------------ */

export function CopyButton({ value, label }: { value: string; label?: string }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | null>(null);
  useEffect(
    () => () => {
      if (timer.current) window.clearTimeout(timer.current);
    },
    [],
  );
  const onCopy = async () => {
    const ok = await copyText(value);
    if (!ok) return;
    setCopied(true);
    if (timer.current) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), 1600);
  };
  return (
    <button type="button" className={cx('copy-btn', copied && 'is-copied')} onClick={onCopy} aria-label={copied ? 'Copied' : `${label ?? 'Copy'} to clipboard`} title={copied ? 'Copied' : `Copy ${label ?? 'value'}`}>
      <Icon name={copied ? 'check' : 'copy'} size={13} />
    </button>
  );
}

/* ------------------------------------------------------------------ */
/* Monospace value with copy button                                    */
/* ------------------------------------------------------------------ */

export function MonoValue({ value, display, copyLabel, truncate = true }: { value: string; display?: string; copyLabel?: string; truncate?: boolean }) {
  if (!value) return <span className="dv-empty">—</span>;
  return (
    <span className="mono-value" title={value}>
      <span className={cx('mono', truncate && 'truncate')}>{display ?? value}</span>
      <CopyButton value={value} label={copyLabel} />
    </span>
  );
}

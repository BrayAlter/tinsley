import type { CSSProperties } from 'react';
import { cx } from '../format';

/**
 * Owner-commissioned BLUEPRINT emblem (commissioned concept, supplied 2026-12-27).
 *
 * The mark is an engineering compass / instrument rose: twelve gold index blocks
 * around a brass ring, a dashed calibration ring, and an ivory needle over a navy
 * arrowhead. Keep the geometry intact; size and colour are the only variants.
 */
export function BrandEmblem({
  size = 40,
  className,
  title,
  tone = 'default',
}: {
  size?: number;
  className?: string;
  title?: string;
  tone?: 'default' | 'mono';
}) {
  const labelled = Boolean(title);
  return (
    <svg
      className={cx('brand-emblem', tone === 'mono' && 'is-mono', className)}
      width={size}
      height={size}
      viewBox="0 0 100 100"
      role={labelled ? 'img' : undefined}
      aria-label={title}
      aria-hidden={labelled ? undefined : true}
      focusable="false"
      style={{ '--emblem-size': `${size}px` } as CSSProperties}
    >
      <g className="brand-emblem-lines" stroke="currentColor" fill="none">
        {Array.from({ length: 12 }, (_, index) => (
          <rect
            key={index}
            x="45"
            y="4"
            width="10"
            height="12"
            rx="1"
            className="brand-emblem-index"
            transform={`rotate(${index * 30} 50 50)`}
          />
        ))}
        <circle cx="50" cy="50" r="36" strokeWidth="4" />
        <circle cx="50" cy="50" r="29" strokeWidth="0.7" strokeDasharray="2 4" />
        <path d="M50 22 L27 79 L50 64 L73 79 Z" className="brand-emblem-arrow" strokeWidth="3" />
        <path d="M37 57 H63 M50 8 V22" strokeWidth="2" />
        <circle cx="50" cy="28" r="7" className="brand-emblem-hub" strokeWidth="2" />
        <path d="M50 23 L52 28 L50 33 L48 28 Z" className="brand-emblem-needle" stroke="none" />
      </g>
    </svg>
  );
}

export function BrandWordmark({ className, compact = false }: { className?: string; compact?: boolean }) {
  return (
    <span className={cx('brand-wordmark', compact && 'is-compact', className)}>
      <span className="brand-wordmark-name">BLUEPRINT</span>
      {!compact ? <span className="brand-wordmark-sub">Tinsley Administration Suite</span> : null}
    </span>
  );
}

/** Full horizontal lockup: emblem on the left, stacked name and suite line on the right. */
export function BrandLogo({
  size = 40,
  className,
  showSub = true,
  title = 'BLUEPRINT — Tinsley Administration Suite',
}: {
  size?: number;
  className?: string;
  showSub?: boolean;
  title?: string;
}) {
  return (
    <span className={cx('brand-logo', className)} aria-label={title} role="img">
      <BrandEmblem size={size} />
      <span className={cx('brand-logo-text', !showSub && 'is-single')}>
        <span className="brand-logo-name">BLUEPRINT</span>
        {showSub ? <span className="brand-logo-sub">Tinsley Administration Suite</span> : null}
      </span>
    </span>
  );
}

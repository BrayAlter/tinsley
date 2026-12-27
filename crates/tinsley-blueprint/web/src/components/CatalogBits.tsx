// Catalog presentation pieces: icon tile with explicit fallback, rarity pill,
// catalog item picker (typeahead) and the shared safe-icon policy.

import { useEffect, useState } from 'react';
import type { Id } from '../types';
import { cx, text, toNum } from '../format';

export type ItemIconSize = 'xs' | 'sm' | 'md' | 'lg' | 'xl';

/**
 * Only same-origin API assets or inline data images are ever rendered. The suite
 * never fetches runtime assets from the internet (CSP: img-src 'self' data:).
 */
export function safeIconUrl(url: string | null | undefined): string | null {
  if (!url) return null;
  const u = url.trim();
  if (u.startsWith('/api/') || u.startsWith('data:image/')) return u;
  return null;
}

export type RarityTone = 'r0' | 'r1' | 'r2' | 'r3' | 'r4' | 'r5';

export function rarityTone(rarity: number | null | undefined): RarityTone {
  const n = toNum(rarity);
  if (n === null || n <= 0) return 'r0';
  if (n === 1) return 'r1';
  if (n === 2) return 'r2';
  if (n === 3) return 'r3';
  if (n === 4) return 'r4';
  return 'r5';
}

export function categoryCode(category: string | null | undefined): string {
  const raw = (category ?? '').trim();
  if (!raw) return '··';
  const words = raw.split(/[\s_-]+/).filter(Boolean);
  if (words.length >= 2) return (words[0][0] + words[1][0]).toUpperCase();
  const letters = raw.replace(/[^a-zA-Z0-9]/g, '');
  return letters ? letters.slice(0, 2).toUpperCase() : '··';
}

export function itemMonogram(name?: string | null, category?: string | null): string {
  const n = (name ?? '').trim();
  // Placeholder names ("Item #123", "Character 101") fall back to category initials.
  if (n && !/^(Item|Character)\s+#?\s*\d+$/i.test(n)) {
    // Deterministic initials from the first two real word starts, ignoring quotes/punctuation.
    const initials = n
      .split(/\s+/)
      .map((w) => {
        const m = w.match(/[A-Za-z0-9]+/);
        return m ? m[0][0] : '';
      })
      .filter(Boolean);
    if (initials.length >= 2) return (initials[0] + initials[1]).toUpperCase();
    const alnum = n.replace(/[^A-Za-z0-9]/g, '');
    if (alnum.length > 0) return alnum.slice(0, 2).toUpperCase();
  }
  return categoryCode(category);
}

export function ItemIcon({
  item,
  size = 'md',
  className,
  portrait = false,
}: {
  item: { id: Id; name?: string | null; category?: string | null; rarity?: number | null; icon_url?: string | null };
  size?: ItemIconSize;
  className?: string;
  /** Fill-oriented portrait treatment for character art (CSS decides exact sizing). */
  portrait?: boolean;
}) {
  const src = safeIconUrl(item.icon_url);
  const [failed, setFailed] = useState(false);
  const [aspect, setAspect] = useState<'square' | 'tall' | 'wide' | null>(null);
  useEffect(() => {
    setFailed(false);
    setAspect(null);
  }, [src]);
  const tone = rarityTone(item.rarity);
  const label = item.name || `Item #${text(item.id)}`;

  if (src && !failed) {
    return (
      <span
        className={cx(
          'item-icon',
          `item-icon-${size}`,
          `rarity-${tone}`,
          portrait && 'item-icon-portrait',
          portrait && aspect && `item-icon-${aspect}`,
          className,
        )}
      >
        <img
          src={src}
          alt=""
          loading={portrait ? 'eager' : 'lazy'}
          decoding={portrait ? 'sync' : 'async'}
          draggable={false}
          onLoad={(e) => {
            const img = e.currentTarget;
            if (!img.naturalWidth || !img.naturalHeight) return;
            const ratio = img.naturalWidth / img.naturalHeight;
            setAspect(ratio > 1.12 ? 'wide' : ratio < 0.86 ? 'tall' : 'square');
          }}
          onError={() => setFailed(true)}
        />
      </span>
    );
  }
  return (
    <span
      className={cx(
        'item-icon',
        'item-icon-fallback',
        `item-icon-${size}`,
        `rarity-${tone}`,
        portrait && 'item-icon-portrait',
        portrait && 'item-icon-emblem',
        className,
      )}
      role="img"
      aria-label={`${label} — no extracted icon available`}
      title="No extracted asset is available for this item — showing an explicit fallback tile."
    >
      <span className="item-icon-code" aria-hidden="true">
        {itemMonogram(item.name, item.category)}
      </span>
      <span className="item-icon-missing" aria-hidden="true">
        No asset
      </span>
    </span>
  );
}

export function rarityLabel(rarity: number | null | undefined): string {
  const n = toNum(rarity);
  return n === null ? 'Unranked' : `Rarity ${n}`;
}

export function RarityPill({ rarity }: { rarity: number | null | undefined }) {
  const n = toNum(rarity);
  return (
    <span className={cx('rarity-pill', `rarity-${rarityTone(n)}`)} title="Rarity tier reported by the catalog API">
      <span className="rarity-diamond" aria-hidden="true" />
      {rarityLabel(n)}
    </span>
  );
}

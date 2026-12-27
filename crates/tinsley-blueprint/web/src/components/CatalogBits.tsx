// Catalog presentation pieces: icon tile with explicit fallback, rarity pill,
// catalog item picker (typeahead) and the shared safe-icon policy.

import { useEffect, useId, useRef, useState } from 'react';
import { ApiError, api, toApiError } from '../api';
import { useDebounced } from '../hooks';
import { rememberItems } from '../names';
import { normalizeCatalogPage } from '../normalize';
import type { CatalogItem, CatalogPage, Id } from '../types';
import { cx, text, toNum } from '../format';
import { Icon } from './Icons';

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

/* ------------------------------------------------------------------ */
/* Catalog ItemPicker (typeahead against GET /api/catalog?q=)          */
/* ------------------------------------------------------------------ */

export function ItemPicker({
  onPick,
  placeholder = 'Search the catalog by name or ID…',
  id,
  excludeIds,
  autoFocus,
  ariaLabel,
}: {
  onPick: (item: CatalogItem) => void;
  placeholder?: string;
  id?: string;
  excludeIds?: Id[];
  autoFocus?: boolean;
  ariaLabel?: string;
}) {
  const [query, setQuery] = useState('');
  const debounced = useDebounced(query, 260);
  const [results, setResults] = useState<CatalogItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  const [active, setActive] = useState(0);
  const seq = useRef(0);
  const listId = useId();
  const trimmed = debounced.trim();

  useEffect(() => {
    if (!trimmed) {
      setResults([]);
      setLoading(false);
      setError(null);
      return;
    }
    const mySeq = ++seq.current;
    let cancelled = false;
    setLoading(true);
    setError(null);
    api<CatalogPage>(`/api/catalog?q=${encodeURIComponent(trimmed)}&limit=12&sort=name`)
      .then((raw) => {
        if (cancelled || mySeq !== seq.current) return;
        const page = normalizeCatalogPage(raw);
        rememberItems(page.items);
        setResults(page.items);
        setLoading(false);
        setActive(0);
      })
      .catch((err: unknown) => {
        if (cancelled || mySeq !== seq.current) return;
        setError(toApiError(err));
        setResults([]);
        setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [trimmed]);

  const excluded = new Set((excludeIds ?? []).map(text));
  const visible = results.filter((r) => !excluded.has(text(r.id)));
  const activeIndex = Math.min(active, Math.max(0, visible.length - 1));

  const pick = (item: CatalogItem | undefined) => {
    if (!item) return;
    onPick(item);
    setQuery('');
    setResults([]);
    setActive(0);
  };

  const open = trimmed.length > 0;

  return (
    <div className="item-picker">
      <div className="search-input">
        <Icon name="search" size={15} />
        <input
          id={id}
          className="input"
          type="text"
          role="combobox"
          aria-expanded={open}
          aria-controls={listId}
          aria-autocomplete="list"
          aria-label={ariaLabel ?? 'Search catalog items'}
          autoComplete="off"
          spellCheck={false}
          placeholder={placeholder}
          value={query}
          autoFocus={autoFocus}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              setActive((a) => Math.min(Math.max(0, visible.length - 1), a + 1));
            } else if (e.key === 'ArrowUp') {
              e.preventDefault();
              setActive((a) => Math.max(0, a - 1));
            } else if (e.key === 'Enter') {
              if (open && visible[activeIndex]) {
                e.preventDefault();
                pick(visible[activeIndex]);
              }
            } else if (e.key === 'Escape') {
              setQuery('');
              setResults([]);
            }
          }}
        />
        {query ? (
          <button
            type="button"
            className="search-clear"
            onClick={() => {
              setQuery('');
              setResults([]);
            }}
            aria-label="Clear item search"
          >
            <Icon name="close" size={13} />
          </button>
        ) : null}
      </div>
      {open ? (
        <div className="picker-pop" id={listId} role="listbox" aria-label="Catalog item results">
          {loading && visible.length === 0 ? <div className="picker-note">Searching the catalog…</div> : null}
          {error ? <div className="picker-note picker-error">Catalog search failed: {error.message}</div> : null}
          {!loading && !error && visible.length === 0 ? <div className="picker-note">No catalog items match “{trimmed}”.</div> : null}
          {visible.map((item, i) => (
            <button
              key={text(item.id)}
              type="button"
              role="option"
              aria-selected={i === activeIndex}
              className={cx('picker-option', i === activeIndex && 'is-active')}
              onMouseEnter={() => setActive(i)}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => pick(item)}
            >
              <ItemIcon item={item} size="xs" />
              <span className="picker-option-main">
                <span className="picker-option-name">{item.name || `Item #${text(item.id)}`}</span>
                <span className="picker-option-meta mono">
                  #{text(item.id)} · {item.category}
                </span>
              </span>
              <RarityPill rarity={item.rarity} />
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}

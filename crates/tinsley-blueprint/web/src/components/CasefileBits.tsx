// Shared casefile presentation primitives used by the player casefile views.
// Mirrors the accepted Phase II casefile components so database mode keeps the
// same Gilded Workshop hierarchy, portrait card and tabbed dossier structure.

import { useEffect, useMemo, useState } from 'react';
import type { ReactNode } from 'react';
import { api } from '../api';
import { normalizeCatalogItem } from '../normalize';
import { fallbackItemLabel, itemKey, rememberItems } from '../names';
import type { CatalogItem, Id } from '../types';
import { cx, text } from '../format';

export type DossierTab = 'overview' | 'roster' | 'inventory' | 'mail' | 'technical';

export const DOSSIER_TABS: {
  id: DossierTab;
  label: string;
  icon: 'file' | 'users' | 'package' | 'mail' | 'terminal';
}[] = [
  { id: 'overview', label: 'Overview', icon: 'file' },
  { id: 'roster', label: 'Roster & Team', icon: 'users' },
  { id: 'inventory', label: 'Inventory', icon: 'package' },
  { id: 'mail', label: 'Mail & Progress', icon: 'mail' },
  { id: 'technical', label: 'Technical', icon: 'terminal' },
];

/** Resolve catalog names/rarity/art for a bounded set of entity IDs. */
export function useCatalogItems(ids: Id[]): Record<string, CatalogItem | null> {
  const unique = useMemo(() => {
    const seen = new Map<string, Id>();
    for (const id of ids) {
      const k = text(id);
      if (k && k !== '—' && !seen.has(k)) seen.set(k, id);
    }
    return seen;
  }, [ids]);
  const signature = useMemo(() => Array.from(unique.keys()).sort().join('|'), [unique]);
  const [map, setMap] = useState<Record<string, CatalogItem | null>>({});

  useEffect(() => {
    let cancelled = false;
    const keys = signature ? signature.split('|') : [];
    if (keys.length === 0) {
      setMap({});
      return;
    }
    Promise.all(
      keys.map(async (key) => {
        try {
          const raw = await api<unknown>(`/api/catalog/${encodeURIComponent(key)}`);
          return { key, item: normalizeCatalogItem(raw) };
        } catch {
          return { key, item: null };
        }
      }),
    ).then((results) => {
      if (cancelled) return;
      const out: Record<string, CatalogItem | null> = {};
      const found: CatalogItem[] = [];
      for (const r of results) {
        out[r.key] = r.item;
        if (r.item && r.item.name) found.push(r.item);
      }
      if (found.length > 0) rememberItems(found);
      setMap(out);
    });
    return () => {
      cancelled = true;
    };
  }, [signature]);

  return map;
}

export function gemLabel(id: Id, catalog: Record<string, CatalogItem | null>): string {
  return catalog[itemKey(id)]?.name || fallbackItemLabel(id);
}

export function Vital({
  label,
  value,
  mono,
  sub,
  text: longText,
}: {
  label: string;
  value: string;
  mono?: boolean;
  sub?: string;
  text?: boolean;
}) {
  return (
    <div className="vital">
      <span className="vital-label">{label}</span>
      <span className={cx('vital-value', mono && 'mono', longText && 'is-text')}>{value}</span>
      {sub ? <span className="vital-sub mono">{sub}</span> : null}
    </div>
  );
}

export function Section({
  title,
  sub,
  actions,
  children,
  className,
}: {
  title: string;
  sub?: string;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cx('dossier-section', className)}>
      <header className="dossier-section-head">
        <div className="dossier-section-head-text">
          <h2 className="dossier-section-title">{title}</h2>
          {sub ? <p className="dossier-section-sub">{sub}</p> : null}
        </div>
        {actions ? <div className="dossier-section-actions">{actions}</div> : null}
      </header>
      <div className="dossier-section-body">{children}</div>
    </section>
  );
}

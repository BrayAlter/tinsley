// Item name resolution cache. Reward previews, inventory rows, wallet-less IDs and
// mail prefill only carry item IDs; this cache resolves them through /api/catalog/{id}
// and is warmed by every catalog page load. Nothing is invented: unresolved IDs render
// as "Item #<id>".

import { useEffect, useState } from 'react';
import { api } from './api';
import type { CatalogItem, Id } from './types';
import { text } from './format';

export interface ItemNameInfo {
  id: Id;
  name: string;
  category: string | null;
  rarity: number | null;
}

const cache = new Map<string, ItemNameInfo | null>();
const listeners = new Set<() => void>();

function emit(): void {
  listeners.forEach((fn) => fn());
}

export function itemKey(id: Id): string {
  return text(id);
}

export function fallbackItemLabel(id: Id): string {
  return `Item #${text(id)}`;
}

export function rememberItems(items: ReadonlyArray<Partial<CatalogItem> & { id: Id }>): void {
  let changed = false;
  for (const item of items) {
    const key = itemKey(item.id);
    if (!key) continue;
    const existing = cache.get(key);
    const name = item.name ? String(item.name) : existing?.name ?? '';
    const info: ItemNameInfo = {
      id: item.id,
      name: name || fallbackItemLabel(item.id),
      category: item.category ?? existing?.category ?? null,
      rarity: item.rarity ?? existing?.rarity ?? null,
    };
    if (!existing || existing.name !== info.name || existing.category !== info.category) {
      cache.set(key, info);
      changed = true;
    }
  }
  if (changed) emit();
}

export function rememberItemInfo(info: ItemNameInfo): void {
  cache.set(itemKey(info.id), info);
  emit();
}

async function resolveItem(id: Id): Promise<ItemNameInfo | null> {
  const key = itemKey(id);
  try {
    const item = await api<CatalogItem>(`/api/catalog/${encodeURIComponent(key)}`);
    if (item && item.name) {
      const info: ItemNameInfo = { id: item.id ?? id, name: String(item.name), category: item.category ?? null, rarity: item.rarity ?? null };
      cache.set(key, info);
      emit();
      return info;
    }
    cache.set(key, null);
    emit();
    return null;
  } catch {
    return null;
  }
}

function snapshot(ids: Id[]): Record<string, ItemNameInfo | null> {
  const out: Record<string, ItemNameInfo | null> = {};
  for (const id of ids) {
    const key = itemKey(id);
    if (!key) continue;
    out[key] = cache.get(key) ?? null;
  }
  return out;
}

/** Subscribe to resolved names for a list of item IDs. */
export function useItemNames(ids: Id[]): Record<string, ItemNameInfo | null> {
  const keys = Array.from(new Set(ids.map(itemKey).filter(Boolean)));
  const signature = keys.join('|');
  const [state, setState] = useState<Record<string, ItemNameInfo | null>>(() => snapshot(keys));

  useEffect(() => {
    let cancelled = false;
    const list = signature ? signature.split('|') : [];
    const refresh = () => {
      if (!cancelled) setState(snapshot(list));
    };
    refresh();
    const missing = list.filter((key) => !cache.has(key));
    if (missing.length > 0) {
      Promise.all(missing.map((key) => resolveItem(key))).then(() => refresh());
    }
    listeners.add(refresh);
    return () => {
      cancelled = true;
      listeners.delete(refresh);
    };
  }, [signature]);

  return state;
}

/** Convenience for single-ID components. */
export function useItemName(id: Id | null | undefined): ItemNameInfo | null {
  const ids = id === null || id === undefined || text(id) === '' ? [] : [id];
  const map = useItemNames(ids);
  if (ids.length === 0) return null;
  return map[itemKey(ids[0])] ?? null;
}

export function itemLabelFrom(map: Record<string, ItemNameInfo | null>, id: Id): string {
  const info = map[itemKey(id)];
  return info?.name || fallbackItemLabel(id);
}

export function clearNameCache(): void {
  cache.clear();
  emit();
}

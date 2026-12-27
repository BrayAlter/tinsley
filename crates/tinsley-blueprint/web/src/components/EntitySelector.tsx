import { useEffect, useMemo, useRef, useState } from 'react';
import { api, toApiError } from '../api';
import type { ApiError } from '../api';
import { useDebounced } from '../hooks';
import { cx, fmtNumber, text, toNum } from '../format';
import type { CatalogItem } from '../types';
import { Icon } from './Icons';
import { Modal } from './Modal';
import { rarityLabel, rarityTone } from './CatalogBits';
import {
  EntityArt,
  EntityCard,
  SetArtworkComposition,
  aggregateStats,
  availableRarities,
  entityCategoryLabel,
  entityName,
  entitySubtitle,
  grantableVariants,
  humanStats,
  primaryArtwork,
  rarityRangeText,
  setEffectInfo,
  type SetEffectPresentation,
  variantEffectInfo,
  variantName,
} from './EntityCards';

export interface EntityVariant {
  variant_id?: string;
  item_id: string;
  record_type?: string;
  name?: string | null;
  display_name?: string | null;
  rarity?: number | null;
  drop_level?: number | null;
  equipment_level?: number | null;
  slot?: number | null;
  slot_label?: string | null;
  subtype?: string | null;
  set_id?: number | null;
  set_name?: string | null;
  icon?: string | null;
  icon_url?: string | null;
  icon_resolution?: string | null;
  icon_raw_path?: string | null;
  grantable?: boolean;
  reward_class?: string | null;
  description_status?: string | null;
  description?: string | null;
  description_resolved?: string | null;
  description_preview?: string | null;
  description_params?: string[] | null;
  description_params_source?: string | null;
  description_issues?: string[] | null;
  description_resolution?: Record<string, unknown> | null;
  description_fallback_rejected?: Record<string, unknown> | null;
  stats?: {
    main_attrs?: unknown[];
    sub_attrs?: unknown[];
  } | null;
  raw?: Record<string, unknown> | null;
  warnings?: string[] | null;
}

export interface MemberArtwork {
  entity_id: string;
  name?: string | null;
  slot?: number | null;
  slot_label?: string | null;
  icon?: string | null;
  icon_url?: string | null;
  icon_resolution?: string | null;
  rarity_range?: number[] | null;
}

export interface SetEffectConflict {
  item_id: string;
  name?: string | null;
  rarity?: number | null;
  equipment_level?: number | null;
  params?: string[] | null;
  resolved?: string | null;
  reason?: string | null;
}

export interface SetEffectInfo {
  label?: string | null;
  template?: string | null;
  params?: string[] | null;
  resolved?: string | null;
  source?: string | null;
  status?: string | null;
  conflicts?: SetEffectConflict[] | null;
  issues?: string[] | null;
}

export interface EntityRecord {
  id: string;
  kind?: string;
  category?: string;
  display_name?: string | null;
  name?: string | null;
  subtitle?: string | null;
  summary?: string | null;
  summary_status?: string | null;
  rarity?: number | null;
  rarity_range?: number[] | null;
  icon?: string | null;
  icon_url?: string | null;
  artwork_source?: string | null;
  member_artwork?: MemberArtwork[] | null;
  set_effect?: SetEffectInfo | null;
  effect_conflicts?: SetEffectConflict[] | null;
  character_id?: string | null;
  slot?: number | null;
  slot_label?: string | null;
  set_id?: number | null;
  set_name?: string | null;
  set_info?: Record<string, unknown> | null;
  pieces?: string[] | null;
  acquisition?: {
    mechanism?: string;
    item_ids?: string[];
    grantable?: boolean;
    duplicate_policy?: string;
  } | null;
  variants: EntityVariant[];
  technical?: Record<string, unknown> | null;
  provenance?: Record<string, unknown> | null;
  raw_record_ids?: string[];
  unresolved?: boolean;
  name_resolved?: boolean;
  entity_unresolved?: boolean;
}

export interface EntitySelection {
  item_id: string;
  count: number;
  entity_id: string;
  rarity?: number | null;
  equipment_level?: number | null;
  variant_label: string;
  display_name: string;
  icon_url?: string | null;
  reward_class?: string | null;
  special_acquisition: boolean;
  warnings: string[];
  kind?: string | null;
  category?: string | null;
  slot_label?: string | null;
  set_name?: string | null;
}

export interface SetResolvedAttachment {
  piece_entity_id?: string;
  item_id?: string;
  variant_id?: string;
  display_name?: string;
  rarity?: number | null;
  equipment_level?: number | null;
  slot_label?: string | null;
  icon_url?: string | null;
}

export interface SetResolveResponse {
  ok?: boolean;
  complete?: boolean;
  error?: string;
  set?: { id?: string; name?: string; icon_url?: string | null };
  selection?: { rarity?: number | null; equipment_level?: number | null };
  attachments?: SetResolvedAttachment[];
  errors?: string[];
}

interface ListResponse {
  total?: number;
  limit?: number;
  offset?: number;
  next_offset?: number;
  has_more?: boolean;
  entities?: EntityRecord[];
  matched_variant?: string | null;
}

const PAGE_SIZE = 36;

function mergeEntityPages(prev: EntityRecord[], page: EntityRecord[]): EntityRecord[] {
  const map = new Map<string, EntityRecord>();
  for (const e of prev) map.set(e.id, e);
  for (const e of page) {
    if (!map.has(e.id)) map.set(e.id, e);
  }
  return Array.from(map.values());
}

export function selectionToCatalogItem(sel: EntitySelection): CatalogItem {
  return {
    id: sel.item_id,
    name: sel.display_name || sel.variant_label || `Item #${sel.item_id}`,
    category: sel.category || sel.kind || 'item',
    rarity: sel.rarity ?? null,
    show_type: null,
    use_type: null,
    icon_url: sel.icon_url ?? null,
    description: null,
    hold_limit: null,
    provenance: null,
  };
}

export function EntityThumb({
  iconUrl,
  name,
  rarity,
  tall,
  size = 'md',
}: {
  iconUrl?: string | null;
  name?: string | null;
  rarity?: number | null;
  tall?: boolean;
  size?: 'sm' | 'md' | 'lg';
}) {
  const px = size === 'sm' ? 34 : size === 'lg' ? 72 : 44;
  return (
    <span className={cx('canon-thumb', `rarity-${rarityTone(rarity)}`, tall && 'is-tall')} style={{ width: px, height: px, flexBasis: px }}>
      <EntityArt url={iconUrl} name={name ?? '?'} rarity={rarity} portrait={tall} />
    </span>
  );
}

export function RarityTag({ rarity }: { rarity?: number | null }) {
  const n = toNum(rarity);
  return (
    <span className={cx('canon-rarity', `rarity-${rarityTone(n)}`)} title="Rarity tier from authored catalog data">
      <span className="rarity-diamond" aria-hidden="true" />
      {rarityLabel(n)}
    </span>
  );
}

export function formatStatValue(value: unknown): string {
  if (value === null || value === undefined) return '—';
  if (Array.isArray(value)) return value.map((v) => (typeof v === 'object' ? JSON.stringify(v) : String(v))).join(' · ');
  if (typeof value === 'object') return JSON.stringify(value);
  return String(value);
}

/** Legacy stat-row adapter retained for existing detail views. */
export function statRows(v: EntityVariant): { label: string; value: string }[] {
  return humanStats(v).map((r) => ({ label: r.group === 'main' ? `Main · ${r.label}` : `Secondary · ${r.label}`, value: r.percent ? r.display : `+${r.display}` }));
}

const CATEGORIES: [string, string][] = [
  ['', 'All'],
  ['characters', 'Characters'],
  ['epiphanies', 'Epiphanies'],
  ['implements', 'Implements'],
  ['motives', 'Motives'],
  ['currencies', 'Currencies'],
  ['consumables', 'Consumables'],
  ['materials', 'Materials'],
  ['catalysts', 'Catalysts'],
  ['quest_items', 'Quest items'],
  ['other', 'Other'],
];

const RARITY_FILTERS: [string, string][] = [
  ['', 'Any rarity'],
  ['1', 'Rarity 1'],
  ['2', 'Rarity 2'],
  ['3', 'Rarity 3'],
  ['4', 'Rarity 4'],
  ['5', 'Rarity 5'],
];

interface SelectorProps {
  open: boolean;
  onClose: () => void;
  onSelect: (selection: EntitySelection) => void;
  initialCategory?: string;
  title?: string;
  maxCount?: number;
  /** Multi-add mode keeps the workspace open so several entities/variants can be added. */
  multi?: boolean;
  /** Raw item ids already present in the host composer (prevents duplicate exact variants). */
  attachedItemIds?: string[];
  /** Enable the complete 4-piece equipment set workflow. */
  allowSets?: boolean;
  /** Batch callback for expanded set attachments (four flat selections). */
  onSelectBatch?: (selections: EntitySelection[]) => void;
}

export function EntitySelector({
  open,
  onClose,
  onSelect,
  initialCategory,
  title = 'Add canonical item or character',
  maxCount = 9999,
  multi = false,
  attachedItemIds = [],
  allowSets = false,
  onSelectBatch,
}: SelectorProps) {
  const [query, setQuery] = useState('');
  const debounced = useDebounced(query.trim(), 260);
  const [category, setCategory] = useState(initialCategory ?? '');
  const [rarityFilter, setRarityFilter] = useState('');
  const [sort, setSort] = useState<'name' | 'rarity' | 'id'>('name');
  const [entities, setEntities] = useState<EntityRecord[]>([]);
  const [total, setTotal] = useState(0);
  const [serverOffset, setServerOffset] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [matchedVariant, setMatchedVariant] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [loadMoreError, setLoadMoreError] = useState<ApiError | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const [retryNonce, setRetryNonce] = useState(0);

  const [selected, setSelected] = useState<EntityRecord | null>(null);
  const [detail, setDetail] = useState<EntityRecord | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<ApiError | null>(null);
  const [preferItemId, setPreferItemId] = useState<string | null>(null);

  const [rarity, setItemRarity] = useState<number | null>(null);
  const [level, setItemLevel] = useState<number | null>(null);
  const [variantId, setVariantId] = useState<string | null>(null);
  const [count, setCount] = useState(1);
  const [addedCount, setAddedCount] = useState(0);
  const [addedFlash, setAddedFlash] = useState<string | null>(null);

  // Equipment set workflow state (active only for implement_set entities).
  const [setPieces, setSetPieces] = useState<Record<string, EntityRecord>>({});
  const [setPiecesLoading, setSetPiecesLoading] = useState(false);
  const [setRarity, setSetRarity] = useState<number | null>(null);
  const [setLevel, setSetLevel] = useState<number | null>(null);
  const [setResolve, setSetResolve] = useState<SetResolveResponse | null>(null);
  const [setResolveNonce, setSetResolveNonce] = useState(0);
  const [setResolving, setSetResolving] = useState(false);
  const [setErrors, setSetErrors] = useState<string[]>([]);

  const epochRef = useRef(0);
  const browseRef = useRef<HTMLElement | null>(null);
  const sentinelRef = useRef<HTMLDivElement | null>(null);
  const flashTimerRef = useRef<number | null>(null);
  const loadMoreCtrlRef = useRef<AbortController | null>(null);
  const loadingMoreRef = useRef(false);
  const prevFilterKeyRef = useRef<string | null>(null);
  const emptyPageRef = useRef(0);
  const loadMoreRef = useRef<(() => Promise<void>) | null>(null);

  const filterKey = `${debounced}\u0000${category}\u0000${rarityFilter}\u0000${sort}`;
  const filterKeyRef = useRef(filterKey);
  filterKeyRef.current = filterKey;
  const selectedId = selected?.id ?? null;

  const clearFlashTimer = () => {
    if (flashTimerRef.current !== null) {
      window.clearTimeout(flashTimerRef.current);
      flashTimerRef.current = null;
    }
  };

  const showFlash = (message: string) => {
    clearFlashTimer();
    setAddedFlash(message);
    flashTimerRef.current = window.setTimeout(() => {
      setAddedFlash(null);
      flashTimerRef.current = null;
    }, 2200);
  };

  const resetSelectionState = () => {
    setSelected(null);
    setDetail(null);
    setDetailLoading(false);
    setDetailError(null);
    setPreferItemId(null);
    setItemRarity(null);
    setItemLevel(null);
    setVariantId(null);
    setCount(1);
    setMatchedVariant(null);
    setSetPieces({});
    setSetPiecesLoading(false);
    setSetRarity(null);
    setSetLevel(null);
    setSetResolve(null);
    setSetResolving(false);
    setSetErrors([]);
  };

  const beginSelect = (entity: EntityRecord, prefer: string | null = null) => {
    clearFlashTimer();
    setAddedFlash(null);
    setSelected(entity);
    setDetail(null);
    setDetailLoading(true);
    setDetailError(null);
    setPreferItemId(prefer);
    setItemRarity(null);
    setItemLevel(null);
    setVariantId(null);
    setCount(1);
    setSetPieces({});
    setSetPiecesLoading(false);
    setSetRarity(null);
    setSetLevel(null);
    setSetResolve(null);
    setSetResolving(false);
    setSetErrors([]);
  };

  const buildParams = (offset: number) => {
    const params = new URLSearchParams();
    if (debounced) params.set('q', debounced);
    if (category) params.set('category', category);
    if (rarityFilter) params.set('rarity', rarityFilter);
    params.set('sort', debounced ? 'relevance' : sort);
    params.set('limit', String(PAGE_SIZE));
    params.set('offset', String(offset));
    return params;
  };

  useEffect(() => {
    if (!open) {
      epochRef.current += 1;
      loadMoreCtrlRef.current?.abort();
      clearFlashTimer();
      prevFilterKeyRef.current = null;
      setLoading(false);
      setLoadingMore(false);
      loadingMoreRef.current = false;
      setLoadMoreError(null);
      setEntities([]);
      setTotal(0);
      setServerOffset(0);
      setHasMore(false);
      setError(null);
      setQuery('');
      setCategory(initialCategory ?? '');
      setRarityFilter('');
      setSort('name');
      resetSelectionState();
      setAddedCount(0);
      setAddedFlash(null);
      return;
    }
    prevFilterKeyRef.current = null;
    clearFlashTimer();
    resetSelectionState();
    setQuery('');
    setCategory(initialCategory ?? '');
    setRarityFilter('');
    setSort('name');
    setAddedCount(0);
    setAddedFlash(null);
    setError(null);
    setLoadMoreError(null);
  }, [open, initialCategory]);

  useEffect(
    () => () => {
      clearFlashTimer();
      loadMoreCtrlRef.current?.abort();
    },
    [],
  );

  // Clear any stale selection/detail/config whenever a browse filter changes.
  useEffect(() => {
    if (!open) {
      prevFilterKeyRef.current = null;
      return;
    }
    if (prevFilterKeyRef.current === null) {
      prevFilterKeyRef.current = filterKey;
      return;
    }
    if (prevFilterKeyRef.current === filterKey) return;
    prevFilterKeyRef.current = filterKey;
    clearFlashTimer();
    setAddedFlash(null);
    resetSelectionState();
    if (browseRef.current) browseRef.current.scrollTop = 0;
    const workspace = browseRef.current?.closest('.esel-workspace') as HTMLElement | null;
    if (workspace) workspace.scrollTop = 0;
  }, [open, filterKey]);

  // Initial page / filter-change fetch with epoch + abort discrimination.
  useEffect(() => {
    if (!open) return;
    const epoch = ++epochRef.current;
    loadMoreCtrlRef.current?.abort();
    const ctrl = new AbortController();
    emptyPageRef.current = 0;
    setLoading(true);
    setLoadingMore(false);
    loadingMoreRef.current = false;
    setLoadMoreError(null);
    setError(null);
    setEntities([]);
    setTotal(0);
    setServerOffset(0);
    setHasMore(false);
    setMatchedVariant(null);
    api<ListResponse>(`/api/catalog/entities?${buildParams(0).toString()}`, { signal: ctrl.signal })
      .then((res) => {
        if (epoch !== epochRef.current) return;
        const list = Array.isArray(res.entities) ? res.entities : [];
        const merged = mergeEntityPages([], list);
        const nextTotal = res.total ?? 0;
        setEntities(merged);
        setTotal(nextTotal);
        setServerOffset(list.length);
        const more = typeof res.has_more === 'boolean' ? res.has_more : list.length > 0 && list.length < nextTotal;
        setHasMore(Boolean(more && nextTotal > list.length));
        const mv = res.matched_variant ?? null;
        setMatchedVariant(mv);
        if (!mv) return;
        const found = merged.find((e) => (e.variants ?? []).some((v) => text(v.item_id) === mv));
        if (found) {
          beginSelect(found, mv);
          return;
        }
        // Raw-ID match beyond page 1: resolve the exact raw record and prepend it.
        void api<{ entity?: EntityRecord | null; variant?: EntityVariant | null }>(`/api/catalog/raw/${encodeURIComponent(mv)}`, {
          signal: ctrl.signal,
        })
          .then((rawRes) => {
            if (epoch !== epochRef.current) return;
            const ent = rawRes.entity;
            if (!ent) return;
            const preferred = rawRes.variant ? text(rawRes.variant.item_id) : mv;
            setEntities((prev) => [ent, ...prev.filter((x) => x.id !== ent.id)]);
            beginSelect(ent, preferred);
          })
          .catch(() => {
            /* raw lookup is best-effort; the list remains usable */
          });
      })
      .catch((e) => {
        if (epoch !== epochRef.current) return;
        const ae = toApiError(e);
        if (ae.code !== 'aborted') setError(ae);
      })
      .finally(() => {
        if (epoch === epochRef.current) setLoading(false);
      });
    return () => {
      ctrl.abort();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, filterKey, retryNonce]);

  const loadMore = async () => {
    if (!open || !hasMore || loading || loadingMore || loadingMoreRef.current) return;
    const epoch = epochRef.current;
    const key = filterKeyRef.current;
    const offset = serverOffset;
    const ctrl = new AbortController();
    loadMoreCtrlRef.current?.abort();
    loadMoreCtrlRef.current = ctrl;
    loadingMoreRef.current = true;
    setLoadingMore(true);
    setLoadMoreError(null);
    try {
      const res = await api<ListResponse>(`/api/catalog/entities?${buildParams(offset).toString()}`, { signal: ctrl.signal });
      if (epoch !== epochRef.current || key !== filterKeyRef.current) return;
      const page = Array.isArray(res.entities) ? res.entities : [];
      const nextTotal = res.total ?? total;
      const beforeIds = new Set(entities.map((e) => e.id));
      const newCount = page.filter((e) => !beforeIds.has(e.id)).length;
      setEntities((prev) => mergeEntityPages(prev, page));
      const nextOffset = offset + page.length;
      setServerOffset(nextOffset);
      setTotal(nextTotal);
      const more = typeof res.has_more === 'boolean' ? res.has_more : page.length > 0 && nextOffset < nextTotal;
      if (page.length > 0 && newCount === 0) {
        emptyPageRef.current += 1;
      } else {
        emptyPageRef.current = 0;
      }
      const allowMore = !(newCount === 0 && emptyPageRef.current > 1);
      setHasMore(Boolean(more && allowMore && nextOffset < nextTotal));
      if (page.length > 0 && nextOffset >= nextTotal) {
        setHasMore(false);
      }
    } catch (e) {
      if (ctrl.signal.aborted || epoch !== epochRef.current) return;
      setLoadMoreError(toApiError(e));
    } finally {
      loadingMoreRef.current = false;
      if (epoch === epochRef.current) setLoadingMore(false);
    }
  };
  loadMoreRef.current = loadMore;

  // Progressive enhancement: load the next page when the sentinel scrolls into view.
  useEffect(() => {
    if (!open || !hasMore || loadMoreError) return;
    const node = sentinelRef.current;
    if (!node || typeof IntersectionObserver === 'undefined') return;
    const scroller = node.closest('.esel-browse') as HTMLElement | null;
    const root = scroller && scroller.scrollHeight > scroller.clientHeight ? scroller : null;
    const obs = new IntersectionObserver(
      (entries) => {
        const entry = entries[0];
        if (entry && entry.isIntersecting) void loadMoreRef.current?.();
      },
      { root, rootMargin: '120px 0px' },
    );
    obs.observe(node);
    return () => obs.disconnect();
  }, [open, hasMore, loading, loadingMore, loadMoreError, entities.length]);

  useEffect(() => {
    if (!selectedId) {
      setDetail(null);
      setDetailError(null);
      setDetailLoading(false);
      return;
    }
    let cancelled = false;
    setDetail(null);
    setDetailLoading(true);
    setDetailError(null);
    api<EntityRecord>(`/api/catalog/entities/${encodeURIComponent(selectedId)}`)
      .then((res) => {
        if (cancelled) return;
        if (res.id !== selectedId) return;
        setDetail(res);
      })
      .catch((e) => {
        if (!cancelled) setDetailError(toApiError(e));
      })
      .finally(() => {
        if (!cancelled) setDetailLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedId]);

  const displayEntity = selected && detail && detail.id === selected.id ? detail : null;
  const headerEntity = displayEntity ?? selected;

  const variants = useMemo(() => (displayEntity ? grantableVariants(displayEntity) : []), [displayEntity]);
  const rarityOptions = useMemo(() => (displayEntity ? availableRarities(displayEntity) : []), [displayEntity]);
  const levelOptions = useMemo(() => {
    const set = new Set<number>();
    for (const v of variants) {
      if (rarity !== null && toNum(v.rarity) !== rarity) continue;
      const l = toNum(v.equipment_level);
      if (l !== null) set.add(l);
    }
    return Array.from(set).sort((a, b) => a - b);
  }, [variants, rarity]);

  // Initialise / repair the selected rarity, level and variant from authored data.
  useEffect(() => {
    if (!displayEntity) return;
    if (displayEntity.kind === 'implement_set') {
      setItemRarity(null);
      setItemLevel(null);
      setVariantId(null);
      return;
    }
    const list = grantableVariants(displayEntity);
    if (list.length === 0) {
      setItemRarity(null);
      setItemLevel(null);
      setVariantId(null);
      return;
    }
    const preferred = preferItemId ? list.find((v) => text(v.item_id) === preferItemId) : null;
    if (preferred) {
      const pr = toNum(preferred.rarity);
      const pl = toNum(preferred.equipment_level);
      setItemRarity(pr);
      setItemLevel(pl);
      setVariantId(text(preferred.item_id));
      setPreferItemId(null);
      return;
    }
    let r = rarity;
    if (r === null || !list.some((v) => toNum(v.rarity) === r)) {
      const available = list.map((v) => toNum(v.rarity)).filter((n): n is number => n !== null).sort((a, b) => b - a);
      r = available[0] ?? null;
      setItemRarity(r);
    }
    const levels = Array.from(
      new Set(
        list
          .filter((v) => (r === null ? true : toNum(v.rarity) === r))
          .map((v) => toNum(v.equipment_level))
          .filter((n): n is number => n !== null),
      ),
    ).sort((a, b) => b - a);
    let l = level;
    if (levels.length > 0 && (l === null || !levels.includes(l))) {
      l = levels[0];
      setItemLevel(l);
    } else if (levels.length === 0 && l !== null) {
      setItemLevel(null);
      l = null;
    }
    const matching = list.filter(
      (v) => (r === null || toNum(v.rarity) === r) && (l === null || toNum(v.equipment_level) === l),
    );
    if (!matching.some((v) => text(v.item_id) === variantId)) {
      const next = matching[0] ?? list[0];
      setVariantId(next ? text(next.item_id) : null);
    }
  }, [displayEntity, preferItemId, rarity, level, variantId]);

  // Load all verified member pieces whenever an equipment set is opened.
  useEffect(() => {
    if (!displayEntity || displayEntity.kind !== 'implement_set') {
      setSetPieces({});
      setSetPiecesLoading(false);
      setSetRarity(null);
      setSetLevel(null);
      setSetResolve(null);
      setSetResolving(false);
      setSetErrors([]);
      return;
    }
    let cancelled = false;
    const ids = displayEntity.pieces ?? [];
    setSetPieces({});
    setSetPiecesLoading(true);
    setSetRarity(null);
    setSetLevel(null);
    setSetResolve(null);
    setSetResolving(false);
    setSetErrors([]);
    if (ids.length === 0) {
      setSetPiecesLoading(false);
      setSetErrors(['Implement set has no verified pieces.']);
      return;
    }
    void Promise.all(
      ids.map(async (pid) => {
        try {
          const piece = await api<EntityRecord>(`/api/catalog/entities/${encodeURIComponent(pid)}`);
          return [pid, piece] as const;
        } catch {
          return [pid, null] as const;
        }
      }),
    ).then((entries) => {
      if (cancelled) return;
      const map: Record<string, EntityRecord> = {};
      for (const [pid, piece] of entries) if (piece) map[pid] = piece;
      setSetPieces(map);
      setSetPiecesLoading(false);
      if (Object.keys(map).length < ids.length) {
        setSetRarity(null);
        setSetLevel(null);
        setSetResolving(false);
        setSetErrors(['Could not load all verified set members.']);
        return;
      }
      const pieceList = ids.map((pid) => map[pid]);
      const commonRarities = [1, 2, 3, 4, 5].filter((r) =>
        pieceList.every((p) => grantableVariants(p).some((v) => toNum(v.rarity) === r)),
      );
      const r = commonRarities[commonRarities.length - 1] ?? null;
      setSetRarity(r);
      if (r !== null) {
        const levels = Array.from(
          new Set(
            grantableVariants(pieceList[0])
              .filter((v) => toNum(v.rarity) === r)
              .map((v) => toNum(v.equipment_level))
              .filter((n): n is number => n !== null),
          ),
        )
          .filter((l) =>
            pieceList.every((p) =>
              grantableVariants(p).some((v) => toNum(v.rarity) === r && toNum(v.equipment_level) === l),
            ),
          )
          .sort((a, b) => b - a);
        setSetLevel(levels[0] ?? null);
      } else {
        setSetLevel(null);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [displayEntity]);

  // Authoritative backend set resolution on rarity/level changes.
  useEffect(() => {
    if (!allowSets || !displayEntity || displayEntity.kind !== 'implement_set' || setPiecesLoading) return;
    if (setRarity === null) return;
    const ids = displayEntity.pieces ?? [];
    if (ids.length === 0 || ids.some((pid) => !setPieces[pid])) return;
    let cancelled = false;
    setSetResolving(true);
    setSetResolve(null);
    setSetErrors([]);
    api<SetResolveResponse>('/api/catalog/sets/resolve', {
      method: 'POST',
      body: { entity_id: displayEntity.id, rarity: setRarity, equipment_level: setLevel },
    })
      .then((res) => {
        if (cancelled) return;
        setSetResolve(res);
        if (res.ok !== true) {
          setSetErrors(res.errors?.length ? res.errors : ['This rarity / level combination is not available for every piece.']);
        }
      })
      .catch((e) => {
        if (cancelled) return;
        setSetResolve(null);
        setSetErrors([toApiError(e).message]);
      })
      .finally(() => {
        if (!cancelled) setSetResolving(false);
      });
    return () => {
      cancelled = true;
    };
  }, [allowSets, displayEntity, setRarity, setLevel, setPieces, setPiecesLoading, setResolveNonce]);

  const matchingVariants = useMemo(
    () =>
      variants.filter(
        (v) => (rarity === null || toNum(v.rarity) === rarity) && (level === null || toNum(v.equipment_level) === level),
      ),
    [variants, rarity, level],
  );

  const chosen = useMemo(() => {
    const pool = matchingVariants.length > 0 ? matchingVariants : variants;
    return pool.find((v) => text(v.item_id) === variantId) ?? pool[0] ?? null;
  }, [matchingVariants, variants, variantId]);

  const isSetEntity = headerEntity?.kind === 'implement_set';
  const isCharacter = displayEntity?.kind === 'character';
  const specialAcquisition = chosen?.reward_class === 'character_acquisition' || (isCharacter && Boolean(chosen?.grantable));
  const quantityMax = specialAcquisition ? 1 : maxCount;
  const validCount = Number.isInteger(count) && count >= 1 && count <= quantityMax;
  const attachedSet = useMemo(() => new Set(attachedItemIds.map(text)), [attachedItemIds]);
  const chosenAlreadyAttached = Boolean(chosen && attachedSet.has(text(chosen.item_id)));
  const setPieceList = useMemo(
    () => ((displayEntity?.pieces ?? []).map((pid) => setPieces[pid]).filter(Boolean) as EntityRecord[]),
    [displayEntity, setPieces],
  );
  const setRarityOptions = useMemo(() => {
    if (setPieceList.length === 0) return [];
    return [1, 2, 3, 4, 5].filter((r) =>
      setPieceList.every((p) => grantableVariants(p).some((v) => toNum(v.rarity) === r)),
    );
  }, [setPieceList]);
  const setLevelOptions = useMemo(() => {
    if (setPieceList.length === 0 || setRarity === null) return [];
    const first = grantableVariants(setPieceList[0]).filter((v) => toNum(v.rarity) === setRarity);
    const levels = Array.from(new Set(first.map((v) => toNum(v.equipment_level)).filter((n): n is number => n !== null)));
    return levels
      .filter((l) =>
        setPieceList.every((p) =>
          grantableVariants(p).some((v) => toNum(v.rarity) === setRarity && toNum(v.equipment_level) === l),
        ),
      )
      .sort((a, b) => a - b);
  }, [setPieceList, setRarity]);
  const resolvedMembers = useMemo(() => {
    if (!allowSets || !displayEntity || displayEntity.kind !== 'implement_set' || setResolve?.ok !== true) return [];
    const atts = setResolve.attachments ?? [];
    const pieces = displayEntity.pieces ?? [];
    if (atts.length === 0 || atts.length !== pieces.length) return [];
    const out: { piece: EntityRecord; variant: EntityVariant; attachment: SetResolvedAttachment }[] = [];
    const seen = new Set<string>();
    for (const pid of pieces) {
      const att = atts.find((a) => a.piece_entity_id === pid);
      if (!att) return [];
      const piece = setPieces[pid];
      if (!piece) return [];
      const itemId = text(att.item_id);
      if (!itemId || seen.has(itemId)) return [];
      const variant = (piece.variants ?? []).find((v) => text(v.item_id) === itemId && v.grantable === true);
      if (!variant) return [];
      if (setRarity !== null && toNum(att.rarity ?? variant.rarity) !== setRarity) return [];
      if (setLevel !== null && toNum(att.equipment_level ?? variant.equipment_level) !== setLevel) return [];
      seen.add(itemId);
      out.push({ piece, variant, attachment: att });
    }
    return out;
  }, [allowSets, displayEntity, setResolve, setPieces, setRarity, setLevel]);
  const setPieceCount = (displayEntity?.pieces ?? []).length;
  const setModeActive = Boolean(allowSets && displayEntity && displayEntity.kind === 'implement_set');
  const setComplete = Boolean(
    setModeActive &&
      displayEntity &&
      displayEntity.kind === 'implement_set' &&
      setResolve?.ok === true &&
      setResolve.complete !== false &&
      setPieceCount > 0 &&
      resolvedMembers.length === setPieceCount &&
      resolvedMembers.every((m) =>
        Boolean(m.attachment.piece_entity_id && (displayEntity.pieces ?? []).includes(m.attachment.piece_entity_id)),
      ),
  );
  const setAttachedMembers = resolvedMembers.filter((m) => attachedSet.has(text(m.attachment.item_id)));
  const setAlreadyAttached = setAttachedMembers.length > 0;
  const combinedStats = useMemo(
    () => aggregateStats(resolvedMembers.map((m) => m.variant)),
    [resolvedMembers],
  );
  const activeSetEffect = useMemo(
    () => (displayEntity?.kind === 'implement_set' ? setEffectInfo(displayEntity) : null),
    [displayEntity],
  );
  const canAdd = isSetEntity
    ? Boolean(
        setModeActive &&
          setComplete &&
          !setAlreadyAttached &&
          validCount &&
          !setResolving &&
          !setPiecesLoading &&
          setErrors.length === 0,
      )
    : Boolean(displayEntity && chosen && validCount && !chosenAlreadyAttached);
  const chosenStats = chosen ? humanStats(chosen) : [];
  const chosenEffect = displayEntity
    ? displayEntity.kind === 'implement_set'
      ? setEffectInfo(displayEntity)
      : variantEffectInfo(displayEntity, chosen)
    : null;
  const art = headerEntity ? primaryArtwork(headerEntity) : null;
  const isTechnicalWarning = (w: string) =>
    /sibling_consensus icon replacement|effect description values inherited|set showcase record is not a directly grantable/i.test(w);
  const chosenWarnings = chosen?.warnings ?? [];
  const visibleWarnings = chosenWarnings.filter((w) => !isTechnicalWarning(w));
  const technicalWarnings = chosenWarnings.filter((w) => isTechnicalWarning(w));
  const fixedCharacterRarity = Boolean(isCharacter && rarityOptions.length <= 1);
  const setConflicts =
    displayEntity?.kind === 'implement_set'
      ? ((chosenEffect as SetEffectPresentation | null)?.conflicts ?? [])
      : [];

  const selectSetRarity = (r: number) => {
    setSetResolving(true);
    setSetResolve(null);
    setSetErrors([]);
    setSetRarity(r);
    setSetResolveNonce((n) => n + 1);
    const first = setPieceList[0];
    if (!first) {
      setSetLevel(null);
      return;
    }
    const levels = Array.from(
      new Set(
        grantableVariants(first)
          .filter((v) => toNum(v.rarity) === r)
          .map((v) => toNum(v.equipment_level))
          .filter((n): n is number => n !== null),
      ),
    )
      .filter((l) =>
        setPieceList.every((p) =>
          grantableVariants(p).some((v) => toNum(v.rarity) === r && toNum(v.equipment_level) === l),
        ),
      )
      .sort((a, b) => b - a);
    setSetLevel(levels[0] ?? null);
  };

  const selectSetLevel = (l: number) => {
    setSetResolving(true);
    setSetResolve(null);
    setSetErrors([]);
    setSetLevel(l);
    setSetResolveNonce((n) => n + 1);
  };

  const buildSelection = (): EntitySelection | null => {
    if (!displayEntity || displayEntity.kind === 'implement_set' || !chosen) return null;
    if (selected && displayEntity.id !== selected.id) return null;
    return {
      item_id: text(chosen.item_id),
      count: specialAcquisition ? 1 : count,
      entity_id: displayEntity.id,
      rarity: toNum(chosen.rarity),
      equipment_level: toNum(chosen.equipment_level),
      variant_label: variantName(displayEntity, chosen),
      display_name: variantName(displayEntity, chosen),
      icon_url: chosen.icon_url ?? displayEntity.icon_url ?? null,
      reward_class: chosen.reward_class ?? null,
      special_acquisition: specialAcquisition,
      warnings: chosen.warnings ?? [],
      kind: displayEntity.kind ?? null,
      category: displayEntity.category ?? null,
      slot_label: chosen.slot_label ?? displayEntity.slot_label ?? null,
      set_name: displayEntity.set_name ?? chosen.set_name ?? null,
    };
  };

  const buildSetSelections = (): EntitySelection[] => {
    if (!setModeActive || !allowSets || !displayEntity || displayEntity.kind !== 'implement_set') return [];
    if (!selected || displayEntity.id !== selected.id) return [];
    if (!setComplete || setAlreadyAttached || !validCount) return [];
    if (resolvedMembers.length !== setPieceCount || setPieceCount === 0) return [];
    const qty = count;
    const batch: EntitySelection[] = [];
    for (const member of resolvedMembers) {
      const att = member.attachment;
      const itemId = text(att.item_id);
      const pieceId = text(att.piece_entity_id);
      if (!itemId || !pieceId) return [];
      const label = att.display_name || variantName(member.piece, member.variant);
      batch.push({
        item_id: itemId,
        count: qty,
        entity_id: pieceId,
        rarity: toNum(att.rarity ?? member.variant.rarity),
        equipment_level: toNum(att.equipment_level ?? member.variant.equipment_level),
        variant_label: label,
        display_name: label,
        icon_url: att.icon_url ?? member.variant.icon_url ?? primaryArtwork(member.piece).url ?? null,
        reward_class: member.variant.reward_class ?? null,
        special_acquisition: false,
        warnings: member.variant.warnings ?? [],
        kind: member.piece.kind ?? 'implement_piece',
        category: member.piece.category ?? 'implements',
        slot_label: att.slot_label ?? member.variant.slot_label ?? member.piece.slot_label ?? null,
        set_name: displayEntity.set_name ?? entityName(displayEntity),
      });
    }
    if (batch.length !== setPieceCount || new Set(batch.map((s) => s.item_id)).size !== batch.length) return [];
    return batch;
  };

  const addSelection = () => {
    if (isSetEntity) {
      if (!allowSets) return;
      if (!displayEntity || displayEntity.kind !== 'implement_set') return;
      const batch = buildSetSelections();
      if (batch.length === 0 || batch.length !== (displayEntity.pieces ?? []).length) return;
      if (onSelectBatch) onSelectBatch(batch);
      else batch.forEach((sel) => onSelect(sel));
      if (multi) {
        setAddedCount((n) => n + batch.length);
        showFlash(
          `${entityName(displayEntity)} · R${setRarity ?? '—'}${setLevel !== null ? ` · Lv ${setLevel}` : ''} · ${batch.length}-piece set added`,
        );
      }
      return;
    }
    const sel = buildSelection();
    if (!sel) return;
    onSelect(sel);
    if (multi) {
      setAddedCount((n) => n + 1);
      showFlash(
        `${sel.display_name} · ${rarityLabel(sel.rarity)}${sel.equipment_level !== null && sel.equipment_level !== undefined ? ` · Lv ${sel.equipment_level}` : ''} added`,
      );
    }
  };

  const footerNote = (() => {
    if (!selected) return 'Select an entity card on the left to configure a variant.';
    if (!displayEntity) {
      if (detailError) return 'Could not load entity detail.';
      return detailLoading ? 'Loading verified variants…' : 'Select an entity card on the left to configure a variant.';
    }
    if (isSetEntity) {
      if (!allowSets) return 'Equipment sets attach as a complete 4-piece set only in Sparrow Post and Welcome Mail.';
      if (setPiecesLoading) return 'Loading verified set members…';
      if (setRarity === null && setPieceList.length > 0) return 'No rarity/level combination is verified for all four pieces.';
      if (setResolving) return 'Checking set selection with the backend…';
      if (setErrors.length > 0) return setErrors[0];
      if (setComplete) {
        if (setAlreadyAttached) {
          return `${setAttachedMembers.length} of ${setPieceCount} pieces from this set are already attached. Remove them from the composer or pick another rarity/level.`;
        }
        return `Set resolves to ${setPieceCount} verified pieces for Rarity ${setRarity} · Lv ${setLevel ?? '—'}.`;
      }
      return 'Select a rarity and level that resolves all pieces.';
    }
    if (chosenAlreadyAttached) {
      return multi
        ? 'This exact variant is already attached. Choose another rarity, level or entity.'
        : 'This exact variant is already attached.';
    }
    return multi
      ? 'Add several canonical entities or variants, then close to review the composer attachment list.'
      : 'Exact underlying ID is validated by the backend before anything is saved or sent.';
  })();

  const primaryLabel = isSetEntity
    ? setAlreadyAttached
      ? 'Already attached'
      : !allowSets
        ? 'Set attachment unavailable here'
        : `Add complete set (${setPieceCount || 4} pieces)`
    : chosenAlreadyAttached
      ? 'Already attached'
      : multi
        ? 'Add selected variant'
        : 'Use selected variant';

  const footer = multi ? (
    <>
      <span className="esel-foot-note">
        {addedFlash ? (
          <span className="esel-added-flash" role="status">
            <Icon name="check" size={13} /> {addedFlash}
          </span>
        ) : (
          footerNote
        )}
      </span>
      <button type="button" className="btn btn-ghost" onClick={onClose}>
        Done{addedCount > 0 ? ` · ${addedCount} added` : ''}
      </button>
      <button type="button" className="btn btn-primary" disabled={!canAdd} onClick={addSelection}>
        <Icon name={isSetEntity ? 'check' : 'plus'} size={15} /> {primaryLabel}
      </button>
    </>
  ) : (
    <>
      <span className="esel-foot-note">{footerNote}</span>
      <button type="button" className="btn btn-ghost" onClick={onClose}>
        Cancel
      </button>
      <button
        type="button"
        className="btn btn-primary"
        disabled={!canAdd}
        onClick={() => {
          if (canAdd) addSelection();
        }}
      >
        <Icon name="check" size={15} /> {primaryLabel}
      </button>
    </>
  );

  return (
    <Modal open={open} onClose={onClose} title={title} eyebrow="Unified selector · One entity, one workflow" size="xl" bodyClassName="esel-workspace-body" footer={footer}>
      <div className="esel-workspace">
        <section className="esel-browse" aria-label="Canonical entity browser" ref={browseRef}>
          <div className="esel-toolbar">
            <div className="search-input esel-search">
              <Icon name="search" size={15} />
              <input
                className="input"
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search name or raw ID"
                aria-label="Search canonical catalog"
                data-autofocus
              />
              {query ? (
                <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label="Clear search">
                  <Icon name="close" size={13} />
                </button>
              ) : null}
            </div>
            <label className="esel-select-wrap">
              <span className="sr-only">Rarity filter</span>
              <select className="esel-select" value={rarityFilter} onChange={(e) => setRarityFilter(e.target.value)} aria-label="Filter by rarity">
                {RARITY_FILTERS.map(([id, label]) => (
                  <option key={id} value={id}>{label}</option>
                ))}
              </select>
              <Icon name="chevronDown" size={13} className="esel-select-caret" />
            </label>
            <label className="esel-select-wrap">
              <span className="sr-only">Sort</span>
              <select
                className="esel-select"
                value={debounced ? 'relevance' : sort}
                onChange={(e) => setSort(e.target.value as 'name' | 'rarity' | 'id')}
                aria-label="Sort results"
                disabled={Boolean(debounced)}
                title={debounced ? 'Search results are ranked by relevance' : undefined}
              >
                {debounced ? <option value="relevance">Sort: Relevance</option> : null}
                <option value="name">Sort: Name</option>
                <option value="rarity">Sort: Rarity</option>
                <option value="id">Sort: Entity ID</option>
              </select>
              <Icon name="chevronDown" size={13} className="esel-select-caret" />
            </label>
          </div>
          <div className="esel-cats" role="group" aria-label="Categories">
            {CATEGORIES.map(([id, label]) => (
              <button key={id} type="button" className="esel-cat" aria-pressed={category === id} onClick={() => setCategory(id)}>
                {label}
              </button>
            ))}
          </div>
          {error ? (
            <div className="inline-alert warn" role="alert">
              Could not load catalog: {error.message}{' '}
              <button type="button" className="btn btn-sm btn-ghost" onClick={() => setRetryNonce((n) => n + 1)}>
                Retry
              </button>
            </div>
          ) : null}
          <div className="esel-results-meta">
            <span aria-live="polite">
              {loading
                ? 'Searching…'
                : total === 0
                  ? `0 of 0 canonical entities${debounced ? ` matching “${debounced}”` : ''}`
                  : !hasMore && entities.length >= total
                    ? `${fmtNumber(total)} canonical ${total === 1 ? 'entity' : 'entities'}${debounced ? ` matching “${debounced}”` : ''} · select a card to configure`
                    : `Showing ${fmtNumber(entities.length > 0 ? 1 : 0)}–${fmtNumber(entities.length)} of ${fmtNumber(total)}${debounced ? ` matching “${debounced}”` : ''} · select a card to configure`}
              {matchedVariant ? ` · raw ID matched variant ${matchedVariant}` : ''}
            </span>
            {attachedSet.size > 0 ? <span className="esel-attached-count">{attachedSet.size} already attached</span> : null}
          </div>
          {!error && !loading && entities.length === 0 ? (
            <p className="esel-empty">No canonical entities matched. Try a name, category or exact raw item ID.</p>
          ) : null}
          <div className="esel-grid" aria-busy={loading || loadingMore}>
            {entities.map((e) => (
              <EntityCard
                key={e.id}
                entity={e}
                compact
                selected={selected?.id === e.id}
                onSelect={(id) => {
                  const found = entities.find((x) => x.id === id) ?? null;
                  if (found && found.id !== selected?.id) {
                    beginSelect(found, null);
                  }
                }}
              />
            ))}
          </div>
          <div ref={sentinelRef} className="esel-sentinel" aria-hidden="true" />
          {hasMore || loadingMore || loadMoreError || entities.length > 0 ? (
            <div className="esel-loadmore" role="group" aria-label="More results">
              <span className="esel-loadmore-status">
                {loadingMore
                  ? `Loading more… ${fmtNumber(entities.length)} of ${fmtNumber(total)} loaded`
                  : !hasMore
                    ? total > 0
                      ? `All ${fmtNumber(total)} shown`
                      : ''
                    : `${fmtNumber(entities.length)} of ${fmtNumber(total)} loaded`}
              </span>
              {loadMoreError ? (
                <span className="esel-loadmore-error" role="alert">
                  Could not load more: {loadMoreError.message}
                  <button type="button" className="btn btn-sm btn-ghost" onClick={() => void loadMore()}>
                    Retry
                  </button>
                </span>
              ) : null}
              {hasMore && !loadMoreError ? (
                <button
                  type="button"
                  className="btn btn-ghost esel-loadmore-btn"
                  disabled={loadingMore || loading}
                  onClick={() => void loadMore()}
                >
                  {loadingMore ? 'Loading…' : 'Load more canonical entities'}
                </button>
              ) : null}
            </div>
          ) : null}
        </section>

        <aside className="esel-config" aria-label="Selected entity configuration">
          {!headerEntity ? (
            <div className="esel-config-empty">
              <span className="esel-empty-art" aria-hidden="true">
                <Icon name="grid" size={26} />
              </span>
              <strong>Select a canonical entity</strong>
              <p>Pick an artwork card on the left, then choose a supported rarity and level. Only authored variant combinations are offered.</p>
            </div>
          ) : (
            <>
              <div className="esel-config-head">
                <div className="esel-config-art">
                  {headerEntity.kind === 'implement_set' ? (
                    <SetArtworkComposition entity={headerEntity} />
                  ) : (
                    <EntityArt url={art?.url} name={entityName(headerEntity)} rarity={chosen?.rarity ?? headerEntity.rarity} portrait={headerEntity.kind === 'character'} />
                  )}
                </div>
                <div className="esel-config-title">
                  <span className="esel-kicker">{entityCategoryLabel(headerEntity)}</span>
                  <h3>{entityName(headerEntity)}</h3>
                  <span className="esel-config-sub">
                    {[entitySubtitle(headerEntity), entityName(headerEntity) !== entityName(headerEntity) ? '' : ''].filter(Boolean).join(' · ') || (headerEntity.kind === 'character' ? 'Character acquisition' : headerEntity.kind === 'implement_set' ? '4 pieces' : 'Item')}
                  </span>
                  <span className="esel-range">{rarityRangeText(headerEntity)}{(headerEntity.pieces ?? []).length > 0 ? ` · ${headerEntity.pieces?.length} pieces` : ''}</span>
                </div>
              </div>

              {detailLoading && !displayEntity ? <p className="esel-note">Loading verified variants…</p> : null}
              {detailError ? <div className="inline-alert warn" role="alert">Could not load entity detail: {detailError.message}</div> : null}

              {displayEntity && displayEntity.kind === 'implement_set' ? (
                !allowSets ? (
                  <div className="set-explorer esel-set-explorer">
                    <div className="inline-alert warn" role="note">
                      Equipment sets attach as a complete 4-piece set only in Sparrow Post and Welcome Mail.
                    </div>
                    <div className="set-explorer-head">
                      <div>
                        <h4>Equipment set</h4>
                        <p className="set-note">This set contains {setPieceCount || 4} verified equipment pieces. Choose an individual piece card to add a single variant.</p>
                      </div>
                    </div>
                    {setPiecesLoading ? <p className="esel-note">Loading verified equipment pieces…</p> : null}
                    {setErrors.length > 0 ? (
                      <ul className="set-errors" role="alert">
                        {setErrors.map((err) => (
                          <li key={err}>{err}</li>
                        ))}
                      </ul>
                    ) : null}
                    <div className="set-members">
                      {(displayEntity.pieces ?? []).map((pid) => {
                        const piece = setPieces[pid];
                        return (
                          <article className="set-member card" key={pid}>
                            <div className="set-member-art">
                              <EntityArt url={piece ? primaryArtwork(piece).url : null} name={piece ? entityName(piece) : pid} rarity={piece?.rarity} />
                            </div>
                            <div className="set-member-body">
                              <span className="set-member-slot">{piece?.slot_label || 'Equipment'}</span>
                              <strong>{piece ? entityName(piece) : pid}</strong>
                              <span className="set-member-meta">
                                {piece
                                  ? rarityRangeText(piece)
                                  : setPiecesLoading
                                    ? 'Loading piece…'
                                    : setErrors.length > 0
                                      ? 'Unavailable'
                                      : 'Loading piece…'}
                              </span>
                            </div>
                          </article>
                        );
                      })}
                    </div>
                  </div>
                ) : (
                  <div className="set-explorer esel-set-explorer">
                    <div className="set-explorer-head">
                      <div>
                        <h4>Equipment set</h4>
                        <p className="set-note">Selected rarity and level resolve all {setPieceCount || 4} verified member variants together.</p>
                      </div>
                      <div className="set-controls">
                        <div className="esel-field">
                          <span className="esel-field-label">Set rarity</span>
                          <div className="esel-chip-row" role="group" aria-label="Set rarity">
                            {setRarityOptions.map((r) => (
                              <button
                                key={r}
                                type="button"
                                className={cx('esel-rarity-chip', `rarity-${rarityTone(r)}`)}
                                aria-pressed={setRarity === r}
                                onClick={() => selectSetRarity(r)}
                              >
                                <span className="rarity-diamond" aria-hidden="true" /> R{r}
                              </button>
                            ))}
                          </div>
                        </div>
                        <div className="esel-field">
                          <span className="esel-field-label">Drop / equipment level</span>
                          <div className="esel-chip-row" role="group" aria-label="Set equipment level">
                            {setLevelOptions.map((l) => (
                              <button
                                key={l}
                                type="button"
                                className="esel-level-chip"
                                aria-pressed={setLevel === l}
                                onClick={() => selectSetLevel(l)}
                              >
                                Lv {l}
                              </button>
                            ))}
                          </div>
                        </div>
                      </div>
                    </div>

                    {setPiecesLoading ? <p className="esel-note">Loading verified equipment pieces…</p> : null}
                    {setRarity === null && !setPiecesLoading && setPieceList.length > 0 && setErrors.length === 0 ? (
                      <div className="inline-alert warn" role="alert">
                        No rarity/level combination is verified for all four pieces.
                      </div>
                    ) : null}
                    {setErrors.length > 0 ? (
                      <ul className="set-errors" role="alert">
                        {setErrors.map((err) => (
                          <li key={err}>{err}</li>
                        ))}
                      </ul>
                    ) : null}
                    {setResolve?.ok === true && setComplete ? (
                      <div className="inline-alert ok" role="status">
                        <Icon name="check" size={14} /> All {resolvedMembers.length} pieces resolve to an authored variant for Rarity {setRarity} · Lv {setLevel ?? '—'}.
                      </div>
                    ) : null}
                    {setResolving && setErrors.length === 0 ? <p className="esel-note">Checking selection with backend…</p> : null}

                    <div className="set-members">
                      {(displayEntity.pieces ?? []).map((pid) => {
                        const member = resolvedMembers.find((m) => m.attachment.piece_entity_id === pid);
                        const piece = setPieces[pid];
                        if (member) {
                          const att = member.attachment;
                          const rows = humanStats(member.variant);
                          return (
                            <article className="set-member card" key={pid}>
                              <div className="set-member-art">
                                <EntityArt
                                  url={att.icon_url ?? member.variant.icon_url ?? primaryArtwork(member.piece).url}
                                  name={entityName(member.piece)}
                                  rarity={att.rarity ?? member.variant.rarity}
                                />
                              </div>
                              <div className="set-member-body">
                                <span className="set-member-slot">
                                  {att.slot_label || member.variant.slot_label || member.piece.slot_label || 'Equipment'}
                                </span>
                                <strong>{entityName(member.piece)}</strong>
                                <span className="set-member-meta">
                                  {rarityLabel(att.rarity ?? member.variant.rarity)} · Lv {att.equipment_level ?? member.variant.equipment_level ?? '—'} · item {text(att.item_id)}
                                </span>
                                {rows.length > 0 ? (
                                  <ul className="set-member-stats">
                                    {rows.map((r) => (
                                      <li key={r.key}>
                                        <span>{r.label}</span>
                                        <strong>{r.percent ? r.display : `+${r.display}`}</strong>
                                      </li>
                                    ))}
                                  </ul>
                                ) : null}
                              </div>
                            </article>
                          );
                        }
                        return (
                          <article className="set-member card" key={pid}>
                            <div className="set-member-art">
                              <EntityArt url={piece ? primaryArtwork(piece).url : null} name={piece ? entityName(piece) : pid} rarity={setRarity} />
                            </div>
                            <div className="set-member-body">
                              <span className="set-member-slot">{piece?.slot_label || 'Equipment'}</span>
                              <strong>{piece ? entityName(piece) : pid}</strong>
                              <span className="set-member-meta">
                                {setPiecesLoading ? 'Loading piece…' : setResolving ? 'Resolving variant…' : 'Variant unavailable for this selection'}
                              </span>
                            </div>
                          </article>
                        );
                      })}
                    </div>

                    <div className="set-totals-grid">
                      <section className="card set-total-card">
                        <h4>Combined base equipment stats</h4>
                        <p className="set-note">
                          Sum of the {resolvedMembers.length || setPieceCount || 4} resolved piece variants at {rarityLabel(setRarity)} · Lv {setLevel ?? '—'}. Unrefined authored base values; secondary refinement is not modeled.
                        </p>
                        {combinedStats.rows.length > 0 ? (
                          <ul className="set-stat-total">
                            {combinedStats.rows.map((r) => (
                              <li key={r.key}>
                                <span>{r.label}</span>
                                <strong>{r.percent ? r.display : `+${r.display}`}</strong>
                              </li>
                            ))}
                          </ul>
                        ) : (
                          <p className="canon-muted">No structured base stats are authored for this selection.</p>
                        )}
                      </section>
                      <section className="card set-total-card">
                        <h4>4-piece set bonus</h4>
                        {activeSetEffect?.text ? (
                          <p className="set-effect-text">{activeSetEffect.text}</p>
                        ) : (
                          <p className="set-effect-text set-unresolved">
                            {activeSetEffect?.note || 'No verified authored set bonus is available for this set.'}
                          </p>
                        )}
                        {activeSetEffect?.text && activeSetEffect.note ? <p className="set-note">{activeSetEffect.note}</p> : null}
                        {activeSetEffect && activeSetEffect.conflicts.length > 0 ? (
                          <div className="set-conflict-note" role="note">
                            <strong>Authored record conflict.</strong> The equipped member variants agree on this 4-piece bonus, but{' '}
                            {activeSetEffect.conflicts.length} authored set record
                            {activeSetEffect.conflicts.length === 1 ? '' : 's'} (
                            {activeSetEffect.conflicts.map((c) => c.item_id).join(', ')}) resolve to different values. The member
                            equipment consensus is shown here; the conflicting records remain visible in Technical details and are not
                            silently rewritten.
                          </div>
                        ) : null}
                        <p className="set-note">
                          Conditional 4-piece set bonus applies when all four pieces are equipped. It is shown separately from combined base
                          equipment statistics and from individual piece stats.
                        </p>
                      </section>
                    </div>

                    {setComplete && setAlreadyAttached ? (
                      <div className="inline-alert warn" role="alert">
                        {setAttachedMembers.length} of {setPieceCount} pieces from this set are already attached (
                        {setAttachedMembers.map((m) => entityName(m.piece)).join(', ')}). Remove them from the composer or pick another
                        rarity/level.
                      </div>
                    ) : null}

                    <div className="esel-field esel-qty">
                      <label className="esel-field-label" htmlFor="esel-set-qty-input">
                        Set quantity (applied to each of the {setPieceCount || 4} pieces)
                      </label>
                      <input
                        id="esel-set-qty-input"
                        className="esel-qty-input"
                        type="number"
                        min={1}
                        max={quantityMax}
                        value={count}
                        onChange={(e) => setCount(Math.max(1, Math.floor(Number(e.target.value) || 1)))}
                      />
                      <span className="esel-note">
                        Expands to {setPieceCount || 4} individual attachments, each with this quantity. Authored per-item hold limits are
                        enforced by the server preview.
                      </span>
                      {!validCount ? (
                        <span className="esel-warning-text">Quantity must be between 1 and {fmtNumber(quantityMax, true)}.</span>
                      ) : null}
                    </div>
                    <p className="canon-muted set-foot-note">
                      Every piece resolves individually to an authored variant before dispatch; incompatible rarity/level combinations are
                      refused instead of substituting pieces.
                    </p>
                  </div>
                )
              ) : displayEntity && variants.length === 0 ? (
                <div className="inline-alert warn" role="alert">This record has no verified grantable variant and cannot be dispatched.</div>
              ) : displayEntity && variants.length > 0 ? (
                <>
                  {fixedCharacterRarity ? (
                    <div className="esel-field esel-character-rarity">
                      <span className="esel-field-label">Character rarity</span>
                      <div className="esel-fixed-rarity" role="group" aria-label="Fixed character rarity">
                        <RarityTag rarity={chosen?.rarity ?? displayEntity.rarity} />
                        <span className="esel-note">Fixed for this character · no rarity selector applies.</span>
                      </div>
                    </div>
                  ) : (
                    <div className="esel-field">
                      <span className="esel-field-label">Rarity</span>
                      <div className="esel-chip-row" role="group" aria-label="Available rarity">
                        {rarityOptions.map((r) => (
                          <button
                            key={r}
                            type="button"
                            className={cx('esel-rarity-chip', `rarity-${rarityTone(r)}`)}
                            aria-pressed={rarity === r}
                            onClick={() => {
                              setItemRarity(r);
                              setPreferItemId(null);
                            }}
                          >
                            <span className="rarity-diamond" aria-hidden="true" />
                            R{r}
                          </button>
                        ))}
                      </div>
                    </div>
                  )}

                  {!isCharacter ? (
                    <div className="esel-field">
                      <span className="esel-field-label">Drop / equipment level</span>
                      {levelOptions.length > 0 ? (
                        <div className="esel-chip-row" role="group" aria-label="Available level">
                          {levelOptions.map((l) => (
                            <button
                              key={l}
                              type="button"
                              className="esel-level-chip"
                              aria-pressed={level === l}
                              onClick={() => {
                                setItemLevel(l);
                                setPreferItemId(null);
                              }}
                            >
                              Lv {l}
                            </button>
                          ))}
                        </div>
                      ) : (
                        <span className="esel-note">Not applicable to this item.</span>
                      )}
                    </div>
                  ) : null}

                  {isCharacter && displayEntity ? (
                    <div className="esel-field esel-character-identity">
                      <span className="esel-field-label">Verified character</span>
                      <ul className="esel-stat-list">
                        <li>
                          <span>Character definition</span>
                          <strong className="mono">{displayEntity.character_id ?? '—'}</strong>
                        </li>
                        <li>
                          <span>Grant mechanism</span>
                          <strong>Character acquisition</strong>
                        </li>
                        <li>
                          <span>Ownership</span>
                          <strong>Claim is idempotent; no duplicate roster entry</strong>
                        </li>
                      </ul>
                    </div>
                  ) : null}

                  {chosen ? (
                    <>
                      <div className="esel-selected-preview">
                        <EntityArt url={chosen.icon_url ?? displayEntity.icon_url} name={variantName(displayEntity, chosen)} rarity={chosen.rarity} portrait={isCharacter} />
                        <div className="esel-selected-text">
                          <strong>{variantName(displayEntity, chosen)}</strong>
                          <span className="esel-selected-badges">
                            {!fixedCharacterRarity ? (
                              <span className={cx('esel-mini-badge', `rarity-${rarityTone(chosen.rarity)}`)}>
                                <span className="rarity-diamond" aria-hidden="true" /> {rarityLabel(chosen.rarity)}
                              </span>
                            ) : null}
                            {!isCharacter && chosen.equipment_level !== null && chosen.equipment_level !== undefined ? <span className="esel-mini-badge">Lv {chosen.equipment_level}</span> : null}
                            {chosen.slot_label ? <span className="esel-mini-badge">{chosen.slot_label}</span> : null}
                          </span>
                          <span className="esel-raw-id">
                            {isCharacter
                              ? 'Verified character acquisition'
                              : chosen.reward_class
                                ? chosen.reward_class.replace(/_/g, ' ')
                                : entityCategoryLabel(displayEntity)}
                          </span>
                        </div>
                      </div>

                      {matchingVariants.length > 1 ? (
                        <div className="esel-field">
                          <span className="esel-field-label">Exact variant</span>
                          <div className="esel-variant-list">
                            {matchingVariants.map((v) => (
                              <button
                                key={text(v.item_id)}
                                type="button"
                                className="esel-variant-option"
                                aria-pressed={text(v.item_id) === text(chosen.item_id)}
                                onClick={() => setVariantId(text(v.item_id))}
                              >
                                <span>{variantName(displayEntity, v)}</span>
                                <span className="mini-label">Rarity {v.rarity ?? '—'}{v.equipment_level !== null && v.equipment_level !== undefined ? ` · Lv ${v.equipment_level}` : ''}</span>
                              </button>
                            ))}
                          </div>
                        </div>
                      ) : null}

                      {chosenStats.length > 0 ? (
                        <div className="esel-field">
                          <span className="esel-field-label">Variant statistics</span>
                          <ul className="esel-stat-list">
                            {chosenStats.map((s) => (
                              <li key={s.key}>
                                <span>{s.label}</span>
                                <strong>{s.percent ? s.display : `+${s.display}`}</strong>
                              </li>
                            ))}
                          </ul>
                        </div>
                      ) : null}

                      {chosenEffect?.text || chosenEffect?.unresolved ? (
                        <div className="esel-field">
                          <span className="esel-field-label">{chosenEffect.label}</span>
                          {chosenEffect.text ? (
                            <>
                              <p className="esel-effect">{chosenEffect.text}</p>
                              {chosenEffect.note ? <span className="esel-note">{chosenEffect.note}</span> : null}
                            </>
                          ) : (
                            <p className="esel-effect set-unresolved">{chosenEffect.note}</p>
                          )}
                        </div>
                      ) : (
                        <div className="esel-field">
                          <span className="esel-field-label">Effect</span>
                          <p className="esel-effect">No authored description is available for this variant.</p>
                        </div>
                      )}

                      {visibleWarnings.length > 0 ? (
                        <ul className="esel-warnings" role="alert">
                          {visibleWarnings.map((w) => (
                            <li key={w}>{w}</li>
                          ))}
                        </ul>
                      ) : null}

                      {isCharacter ? (
                        <div className="esel-field esel-character-grant">
                          <span className="esel-field-label">Grant</span>
                          <p className="esel-effect">Grants one character. Quantity is fixed to 1; duplicate ownership resolves idempotently.</p>
                        </div>
                      ) : (
                        <div className="esel-field esel-qty">
                          <label className="esel-field-label" htmlFor="esel-qty-input">
                            Quantity
                          </label>
                          <input
                            id="esel-qty-input"
                            className="esel-qty-input"
                            type="number"
                            min={1}
                            max={quantityMax}
                            value={count}
                            onChange={(e) => setCount(Math.max(1, Math.floor(Number(e.target.value) || 1)))}
                          />
                          {!validCount ? <span className="esel-warning-text">Quantity must be between 1 and {fmtNumber(quantityMax, true)}.</span> : null}
                        </div>
                      )}

                      <details className="esel-technical">
                        <summary>Technical details</summary>
                        <dl className="esel-kv">
                          <dt>Canonical entity ID</dt>
                          <dd className="mono">{displayEntity.id}</dd>
                          <dt>Canonical key / kind</dt>
                          <dd className="mono">{displayEntity.kind ?? '—'} · {displayEntity.category ?? '—'}</dd>
                          <dt>Raw item ID</dt>
                          <dd className="mono">{text(chosen.item_id)}</dd>
                          <dt>Variant ID</dt>
                          <dd className="mono">{chosen.variant_id ?? text(chosen.item_id)}</dd>
                          <dt>Record type / reward class</dt>
                          <dd className="mono">{chosen.record_type ?? '—'} · {chosen.reward_class ?? '—'}</dd>
                          <dt>Artwork used</dt>
                          <dd className="mono">{chosen.icon ?? displayEntity.icon ?? '—'}</dd>
                          <dt>Original artwork path</dt>
                          <dd className="mono">{chosen.icon_raw_path ?? chosen.icon ?? '—'}</dd>
                          <dt>Mapping provenance</dt>
                          <dd className="mono">{chosen.icon_resolution ?? '—'}{technicalWarnings.some((w) => /sibling_consensus icon replacement/i.test(w)) ? ' · icon replacement from sibling consensus' : ''}</dd>
                          <dt>Description status</dt>
                          <dd className="mono">{chosen.description_status ?? '—'}</dd>
                          <dt>Description params</dt>
                          <dd className="mono">{(chosen.description_params ?? []).join(', ') || '—'} · {(chosen.description_params_source ?? '—')}</dd>
                          <dt>Raw description template</dt>
                          <dd className="mono">{chosen.description ?? '—'}</dd>
                          {chosen.description_issues && chosen.description_issues.length > 0 ? (
                            <>
                              <dt>Description issues</dt>
                              <dd className="mono">{chosen.description_issues.join('; ')}</dd>
                            </>
                          ) : null}
                        </dl>
                        {technicalWarnings.length > 0 ? (
                          <>
                            <span className="esel-field-label">Technical warnings / metadata corrections</span>
                            <ul className="esel-warnings">
                              {technicalWarnings.map((w) => <li key={w}>{w}</li>)}
                            </ul>
                          </>
                        ) : null}
                        {displayEntity.kind === 'implement_set' ? (
                          <>
                            <span className="esel-field-label">Set effect conflicts</span>
                            <p className="esel-effect">
                              {setConflicts.length > 0
                                ? setConflicts.map((c) => `${c.item_id}: ${c.resolved ?? ''}`).join(' · ')
                                : 'No conflicting authored set records.'}
                            </p>
                          </>
                        ) : null}
                        <pre className="esel-technical-json">{JSON.stringify({ provenance: displayEntity.provenance, raw_record: chosen.raw, raw_record_ids: displayEntity.raw_record_ids, description_resolution: chosen.description_resolution, description_fallback_rejected: chosen.description_fallback_rejected, set_effect: displayEntity.set_effect ?? null, member_artwork: displayEntity.member_artwork ?? null }, null, 2)}</pre>
                      </details>
                    </>
                  ) : null}
                </>
              ) : null}
            </>
          )}
        </aside>
      </div>
    </Modal>
  );
}

/** Inline field button that opens the shared canonical selector. */
export function EntityPickField({
  onPick,
  placeholder = 'Choose a canonical item…',
  ariaLabel,
  excludeIds,
  autoFocus,
  initialCategory,
}: {
  onPick: (item: CatalogItem) => void;
  placeholder?: string;
  ariaLabel?: string;
  excludeIds?: (string | number)[];
  autoFocus?: boolean;
  initialCategory?: string;
}) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" className="epick-field" onClick={() => setOpen(true)} aria-label={ariaLabel ?? placeholder} autoFocus={autoFocus}>
        <Icon name="search" size={14} />
        <span>{placeholder}</span>
        <Icon name="chevronRight" size={13} />
      </button>
      <EntitySelector
        open={open}
        onClose={() => setOpen(false)}
        initialCategory={initialCategory}
        title={placeholder}
        onSelect={(sel) => {
          onPick(selectionToCatalogItem(sel));
          setOpen(false);
        }}
        attachedItemIds={(excludeIds ?? []).map((x) => text(x))}
      />
    </>
  );
}

export function titleCategory(e: EntityRecord): string {
  return entityCategoryLabel(e);
}

import { useEffect, useMemo, useState } from 'react';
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
}: SelectorProps) {
  const [query, setQuery] = useState('');
  const debounced = useDebounced(query.trim(), 260);
  const [category, setCategory] = useState(initialCategory ?? '');
  const [rarityFilter, setRarityFilter] = useState('');
  const [sort, setSort] = useState<'name' | 'rarity' | 'id'>('name');
  const [entities, setEntities] = useState<EntityRecord[]>([]);
  const [total, setTotal] = useState(0);
  const [matchedVariant, setMatchedVariant] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);

  const [selected, setSelected] = useState<EntityRecord | null>(null);
  const [detail, setDetail] = useState<EntityRecord | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<ApiError | null>(null);
  const [preferItemId, setPreferItemId] = useState<string | null>(null);

  const [rarity, setRarity] = useState<number | null>(null);
  const [level, setLevel] = useState<number | null>(null);
  const [variantId, setVariantId] = useState<string | null>(null);
  const [count, setCount] = useState(1);
  const [addedCount, setAddedCount] = useState(0);
  const [addedFlash, setAddedFlash] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setSelected(null);
    setDetail(null);
    setRarity(null);
    setLevel(null);
    setVariantId(null);
    setCount(1);
    setError(null);
    setDetailError(null);
    setCategory(initialCategory ?? '');
    setRarityFilter('');
    setSort('name');
    setAddedCount(0);
    setAddedFlash(null);
  }, [open, initialCategory]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    const ctrl = new AbortController();
    setLoading(true);
    setError(null);
    const params = new URLSearchParams();
    if (debounced) params.set('q', debounced);
    if (category) params.set('category', category);
    if (rarityFilter) params.set('rarity', rarityFilter);
    params.set('sort', sort);
    params.set('limit', '36');
    api<{ entities?: EntityRecord[]; total?: number; matched_variant?: string | null }>(`/api/catalog/entities?${params.toString()}`, { signal: ctrl.signal })
      .then((res) => {
        if (cancelled) return;
        setEntities(Array.isArray(res.entities) ? res.entities : []);
        setTotal(res.total ?? 0);
        setMatchedVariant(res.matched_variant ?? null);
      })
      .catch((e) => {
        if (cancelled) return;
        const ae = toApiError(e);
        if (ae.code !== 'aborted') setError(ae);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
      ctrl.abort();
    };
  }, [open, debounced, category, rarityFilter, sort]);

  // A raw ID search narrows the workspace to that canonical entity + variant.
  useEffect(() => {
    if (!open || !matchedVariant || selected) return;
    const found = entities.find((e) => (e.variants ?? []).some((v) => text(v.item_id) === matchedVariant));
    if (found) {
      setSelected(found);
      setPreferItemId(matchedVariant);
    }
  }, [open, matchedVariant, entities, selected]);

  useEffect(() => {
    if (!selected) {
      setDetail(null);
      return;
    }
    let cancelled = false;
    setDetailLoading(true);
    setDetailError(null);
    api<EntityRecord>(`/api/catalog/entities/${encodeURIComponent(selected.id)}`)
      .then((res) => {
        if (cancelled) return;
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
  }, [selected]);

  const rankedEntities = useMemo(() => {
    const q = debounced.toLowerCase();
    if (!q) return entities;
    const kindRank = (k?: string) => (k === 'character' ? 0 : k === 'epiphany' ? 1 : k === 'implement_set' ? 2 : k === 'implement_piece' ? 3 : 4);
    const score = (e: EntityRecord) => {
      const n = entityName(e).toLowerCase();
      const match = n === q ? 0 : n.startsWith(q) ? 1 : n.includes(q) ? 2 : 3;
      return match * 10 + kindRank(e.kind);
    };
    return [...entities].sort((a, b) => score(a) - score(b) || entityName(a).localeCompare(entityName(b)));
  }, [entities, debounced]);

  const variants = useMemo(() => (detail ? grantableVariants(detail) : []), [detail]);
  const rarityOptions = useMemo(() => (detail ? availableRarities(detail) : []), [detail]);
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
    if (!detail) return;
    const list = grantableVariants(detail);
    if (list.length === 0) {
      setRarity(null);
      setLevel(null);
      setVariantId(null);
      return;
    }
    const preferred = preferItemId ? list.find((v) => text(v.item_id) === preferItemId) : null;
    if (preferred) {
      const pr = toNum(preferred.rarity);
      const pl = toNum(preferred.equipment_level);
      setRarity(pr);
      setLevel(pl);
      setVariantId(text(preferred.item_id));
      setPreferItemId(null);
      return;
    }
    let r = rarity;
    if (r === null || !list.some((v) => toNum(v.rarity) === r)) {
      const available = list.map((v) => toNum(v.rarity)).filter((n): n is number => n !== null).sort((a, b) => b - a);
      r = available[0] ?? null;
      setRarity(r);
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
      setLevel(l);
    } else if (levels.length === 0 && l !== null) {
      setLevel(null);
      l = null;
    }
    const matching = list.filter(
      (v) => (r === null || toNum(v.rarity) === r) && (l === null || toNum(v.equipment_level) === l),
    );
    if (!matching.some((v) => text(v.item_id) === variantId)) {
      const next = matching[0] ?? list[0];
      setVariantId(next ? text(next.item_id) : null);
    }
  }, [detail, preferItemId, rarity, level, variantId]);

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

  const displayEntity = detail ?? selected;
  const isCharacter = displayEntity?.kind === 'character';
  const specialAcquisition = chosen?.reward_class === 'character_acquisition' || (isCharacter && Boolean(chosen?.grantable));
  const quantityMax = specialAcquisition ? 1 : maxCount;
  const validCount = Number.isInteger(count) && count >= 1 && count <= quantityMax;
  const attachedSet = useMemo(() => new Set(attachedItemIds.map(text)), [attachedItemIds]);
  const chosenAlreadyAttached = Boolean(chosen && attachedSet.has(text(chosen.item_id)));
  const canAdd = Boolean(displayEntity && chosen && validCount && !chosenAlreadyAttached);
  const chosenStats = chosen ? humanStats(chosen) : [];
  const chosenEffect = displayEntity
    ? displayEntity.kind === 'implement_set'
      ? setEffectInfo(displayEntity)
      : variantEffectInfo(displayEntity, chosen)
    : null;
  const art = displayEntity ? primaryArtwork(displayEntity) : null;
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

  const buildSelection = (): EntitySelection | null => {
    if (!displayEntity || !chosen) return null;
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

  const addSelection = () => {
    const sel = buildSelection();
    if (!sel) return;
    onSelect(sel);
    if (multi) {
      setAddedCount((n) => n + 1);
      setAddedFlash(`${sel.display_name} · ${rarityLabel(sel.rarity)}${sel.equipment_level !== null && sel.equipment_level !== undefined ? ` · Lv ${sel.equipment_level}` : ''} added`);
      window.setTimeout(() => setAddedFlash(null), 2200);
    }
  };

  const footer = multi ? (
    <>
      <span className="esel-foot-note">
        {addedFlash ? (
          <span className="esel-added-flash" role="status">
            <Icon name="check" size={13} /> {addedFlash}
          </span>
        ) : (
          chosenAlreadyAttached ? 'This exact variant is already attached. Choose another rarity, level or entity.' : !displayEntity ? 'Select an entity card on the left to configure a variant.' : 'Add several canonical entities or variants, then close to review the composer attachment list.'
        )}
      </span>
      <button type="button" className="btn btn-ghost" onClick={onClose}>
        Done{addedCount > 0 ? ` · ${addedCount} added` : ''}
      </button>
      <button type="button" className="btn btn-primary" disabled={!canAdd} onClick={addSelection}>
        <Icon name="plus" size={15} /> {chosenAlreadyAttached ? 'Already attached' : 'Add selected variant'}
      </button>
    </>
  ) : (
    <>
      <span className="esel-foot-note">{!displayEntity ? 'Select an entity card on the left to configure a variant.' : chosenAlreadyAttached ? 'This exact variant is already attached.' : 'Exact underlying ID is validated by the backend before anything is saved or sent.'}</span>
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
        <Icon name="check" size={15} /> {chosenAlreadyAttached ? 'Already attached' : 'Use selected variant'}
      </button>
    </>
  );

  return (
    <Modal open={open} onClose={onClose} title={title} eyebrow="Unified selector · One entity, one workflow" size="xl" bodyClassName="esel-workspace-body" footer={footer}>
      <div className="esel-workspace">
        <section className="esel-browse" aria-label="Canonical entity browser">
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
              <select className="esel-select" value={sort} onChange={(e) => setSort(e.target.value as 'name' | 'rarity' | 'id')} aria-label="Sort results">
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
          {error ? <div className="inline-alert warn" role="alert">Could not load catalog: {error.message}</div> : null}
          <div className="esel-results-meta">
            <span>
              {loading ? 'Searching…' : `${fmtNumber(entities.length)} of ${fmtNumber(total)} canonical entities`} · select a card to configure
              {matchedVariant ? ` · raw ID matched variant ${matchedVariant}` : ''}
            </span>
            {attachedSet.size > 0 ? <span className="esel-attached-count">{attachedSet.size} already attached</span> : null}
          </div>
          {!error && !loading && entities.length === 0 ? (
            <p className="esel-empty">No canonical entities matched. Try a name, category or exact raw item ID.</p>
          ) : null}
          <div className="esel-grid" aria-busy={loading}>
            {rankedEntities.map((e) => (
              <EntityCard
                key={e.id}
                entity={e}
                compact
                selected={selected?.id === e.id}
                onSelect={(id) => {
                  const found = entities.find((x) => x.id === id) ?? null;
                  if (found && found.id !== selected?.id) {
                    setSelected(found);
                    setDetail(null);
                    setRarity(null);
                    setLevel(null);
                    setVariantId(null);
                    setPreferItemId(null);
                    setCount(1);
                  }
                }}
              />
            ))}
          </div>
        </section>

        <aside className="esel-config" aria-label="Selected entity configuration">
          {!displayEntity ? (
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
                  <EntityArt url={art?.url} name={entityName(displayEntity)} rarity={chosen?.rarity ?? displayEntity.rarity} portrait={displayEntity.kind === 'character'} />
                </div>
                <div className="esel-config-title">
                  <span className="esel-kicker">{entityCategoryLabel(displayEntity)}</span>
                  <h3>{entityName(displayEntity)}</h3>
                  <span className="esel-config-sub">
                    {[entitySubtitle(displayEntity), entityName(displayEntity) !== entityName(displayEntity) ? '' : ''].filter(Boolean).join(' · ') || (displayEntity.kind === 'character' ? 'Character acquisition' : 'Item')}
                  </span>
                  <span className="esel-range">{rarityRangeText(displayEntity)}{(displayEntity.pieces ?? []).length > 0 ? ` · ${displayEntity.pieces?.length} pieces` : ''}</span>
                </div>
              </div>

              {detailLoading ? <p className="esel-note">Loading verified variants…</p> : null}
              {detailError ? <div className="inline-alert warn" role="alert">Could not load entity detail: {detailError.message}</div> : null}

              {detail && variants.length === 0 ? (
                <div className="inline-alert warn" role="alert">This record has no verified grantable variant and cannot be dispatched.</div>
              ) : null}

              {detail && variants.length > 0 ? (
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
                              setRarity(r);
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
                                setLevel(l);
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

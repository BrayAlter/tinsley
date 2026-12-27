import { useEffect, useMemo, useState } from 'react';
import { api, toApiError } from '../api';
import type { ApiError } from '../api';
import { useDebounced } from '../hooks';
import { cx, fmtNumber, text, toNum } from '../format';
import { Icon } from './Icons';
import { Modal } from './Modal';
import { safeIconUrl, rarityLabel, rarityTone } from './CatalogBits';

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
  stats?: {
    main_attrs?: unknown[];
    sub_attrs?: unknown[];
  } | null;
  raw?: Record<string, unknown> | null;
  warnings?: string[] | null;
}

export interface EntityRecord {
  id: string;
  kind?: string;
  category?: string;
  display_name?: string | null;
  name?: string | null;
  subtitle?: string | null;
  summary?: string | null;
  rarity?: number | null;
  rarity_range?: number[] | null;
  icon?: string | null;
  icon_url?: string | null;
  character_id?: string | null;
  acquisition?: {
    mechanism?: string;
    item_ids?: string[];
    grantable?: boolean;
    duplicate_policy?: string;
  } | null;
  set_id?: number | null;
  set_name?: string | null;
  set_info?: Record<string, unknown> | null;
  pieces?: string[] | null;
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
}

export function EntityThumb({ iconUrl, name, rarity, tall, size = 'md' }: { iconUrl?: string | null; name?: string | null; rarity?: number | null; tall?: boolean; size?: 'sm' | 'md' | 'lg' }) {
  const src = safeIconUrl(iconUrl);
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [src]);
  const tone = rarityTone(rarity);
  const px = size === 'sm' ? 30 : size === 'lg' ? 52 : 40;
  return (
    <span
      className={cx('canon-thumb', `rarity-${tone}`, tall && 'is-tall')}
      style={{ width: px, height: px, flexBasis: px }}
      aria-hidden="true"
    >
      {src && !failed ? (
        <img src={src} alt="" loading="lazy" onError={() => setFailed(true)} />
      ) : (
        <span className="canon-muted" style={{ fontSize: 11, fontWeight: 700 }}>
          {(name ?? '?').slice(0, 2).toUpperCase()}
        </span>
      )}
    </span>
  );
}

export function RarityTag({ rarity }: { rarity?: number | null }) {
  const n = toNum(rarity);
  return (
    <span className={cx('canon-rarity', `rarity-${rarityTone(n)}`)} title="Rarity tier from authored catalog data">
      <span className="rarity-diamond" aria-hidden="true" style={{ display: 'inline-block', marginRight: 4 }} />
      {rarityLabel(n)}
    </span>
  );
}

export function formatStatValue(value: unknown): string {
  if (value === null || value === undefined) return '—';
  if (Array.isArray(value)) {
    return value
      .map((v) => (typeof v === 'object' ? JSON.stringify(v) : String(v)))
      .join(' · ');
  }
  if (typeof value === 'object') return JSON.stringify(value);
  return String(value);
}

export function statRows(v: EntityVariant): { label: string; value: string }[] {
  const rows: { label: string; value: string }[] = [];
  const stats = v.stats;
  if (!stats) return rows;
  for (const key of ['main_attrs', 'sub_attrs'] as const) {
    const arr = stats[key];
    if (!Array.isArray(arr)) continue;
    for (const entry of arr) {
      rows.push({ label: key === 'main_attrs' ? 'Main stat' : 'Secondary stat', value: formatStatValue(entry) });
    }
  }
  return rows;
}

function grantableVariants(e: EntityRecord): EntityVariant[] {
  return (e.variants ?? []).filter((v) => v.grantable);
}

function baseName(e: EntityRecord): string {
  return (e.display_name || e.name || `Entity #${e.id}`).toString();
}

interface SelectorProps {
  open: boolean;
  onClose: () => void;
  onSelect: (selection: EntitySelection) => void;
  /** Restrict the initial category (e.g. "characters"). */
  initialCategory?: string;
  title?: string;
  /** Maximum quantity allowed for ordinary items (defaults to 9999). */
  maxCount?: number;
}

export function EntitySelector({ open, onClose, onSelect, initialCategory, title = 'Select canonical item or character', maxCount = 9999 }: SelectorProps) {
  const [query, setQuery] = useState('');
  const debounced = useDebounced(query.trim(), 260);
  const [category, setCategory] = useState(initialCategory ?? '');
  const [entities, setEntities] = useState<EntityRecord[]>([]);
  const [total, setTotal] = useState(0);
  const [matchedVariant, setMatchedVariant] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  const [selected, setSelected] = useState<EntityRecord | null>(null);
  const [rarity, setRarity] = useState<number | null>(null);
  const [level, setLevel] = useState<number | null>(null);
  const [variantId, setVariantId] = useState<string | null>(null);
  const [count, setCount] = useState(1);
  const [touched, setTouched] = useState(false);

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setCategory(initialCategory ?? '');
    setSelected(null);
    setRarity(null);
    setLevel(null);
    setVariantId(null);
    setCount(1);
    setTouched(false);
    setError(null);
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
    params.set('limit', '48');
    api<{ entities?: EntityRecord[]; total?: number; counts?: Record<string, unknown>; matched_variant?: string | null }>(
      `/api/catalog/entities?${params.toString()}`,
      { signal: ctrl.signal },
    )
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
  }, [open, debounced, category]);

  const variants = useMemo(() => (selected ? grantableVariants(selected) : []), [selected]);
  // If a raw id matched a specific variant, preselect the entity and narrow to it.
  useEffect(() => {
    if (!open || !matchedVariant || selected) return;
    const found = entities.find((e) => (e.variants ?? []).some((v) => text(v.item_id) === matchedVariant));
    if (found) {
      setSelected(found);
      const v = (found.variants ?? []).find((x) => text(x.item_id) === matchedVariant && x.grantable);
      if (v) {
        setRarity(toNum(v.rarity));
        setLevel(toNum(v.equipment_level));
        setVariantId(text(v.item_id));
      }
    }
  }, [open, matchedVariant, entities, selected]);

  // Dynamically restrict rarity options and levels to valid authored combinations.
  const rarityOptions = useMemo(() => {
    const set = new Set<number>();
    for (const v of variants) {
      const r = toNum(v.rarity);
      if (r !== null) set.add(r);
    }
    return Array.from(set).sort((a, b) => a - b);
  }, [variants]);

  useEffect(() => {
    if (!selected) return;
    const list = grantableVariants(selected);
    if (list.length === 0) {
      setRarity(null);
      setLevel(null);
      setVariantId(null);
      return;
    }
    let r = rarity;
    if (r === null || !list.some((v) => toNum(v.rarity) === r)) {
      r = toNum(list[0].rarity);
      setRarity(r);
    }
    const levelsForRarity = Array.from(
      new Set(
        list
          .filter((v) => r === null || toNum(v.rarity) === r)
          .map((v) => toNum(v.equipment_level))
          .filter((n): n is number => n !== null),
      ),
    ).sort((a, b) => a - b);
    let l = level;
    if (levelsForRarity.length > 0 && (l === null || !levelsForRarity.includes(l))) {
      l = levelsForRarity[0];
      setLevel(l);
    } else if (levelsForRarity.length === 0 && l !== null) {
      setLevel(null);
      l = null;
    }
    const matching = list.filter(
      (v) =>
        (r === null || toNum(v.rarity) === r) &&
        (l === null || toNum(v.equipment_level) === l || (levelsForRarity.length === 0 && toNum(v.equipment_level) === null)),
    );
    if (matching.length === 1) {
      setVariantId(text(matching[0].item_id));
    } else if (!matching.some((v) => text(v.item_id) === variantId)) {
      setVariantId(matching.length > 0 ? text(matching[0].item_id) : null);
    }
  }, [selected, rarity, level, variantId]);

  const levelOptions = useMemo(() => {
    const set = new Set<number>();
    for (const v of variants) {
      if (rarity !== null && toNum(v.rarity) !== rarity) continue;
      const l = toNum(v.equipment_level);
      if (l !== null) set.add(l);
    }
    return Array.from(set).sort((a, b) => a - b);
  }, [variants, rarity]);

  const matchingVariants = useMemo(
    () =>
      variants.filter(
        (v) =>
          (rarity === null || toNum(v.rarity) === rarity) &&
          (level === null || toNum(v.equipment_level) === level),
      ),
    [variants, rarity, level],
  );

  const chosen = useMemo(() => {
    const pool = matchingVariants.length > 0 ? matchingVariants : variants;
    return pool.find((v) => text(v.item_id) === variantId) ?? pool[0] ?? null;
  }, [matchingVariants, variants, variantId]);

  const isCharacter = selected?.kind === 'character';
  const specialAcquisition = chosen?.reward_class === 'character_acquisition';
  const validCount = Number.isInteger(count) && count >= 1 && count <= (specialAcquisition ? 1 : maxCount);

  const categories = [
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

  const footer = (
    <div className="wm-actions">
      <button type="button" className="btn btn-ghost" onClick={onClose}>Cancel</button>
      <button
        type="button"
        className="btn btn-primary"
        disabled={!selected || !chosen || !validCount || (isCharacter && !specialAcquisition)}
        onClick={() => {
          setTouched(true);
          if (!selected || !chosen || !validCount) return;
          onSelect({
            item_id: text(chosen.item_id),
            count: specialAcquisition ? 1 : count,
            entity_id: selected.id,
            rarity: toNum(chosen.rarity),
            equipment_level: toNum(chosen.equipment_level),
            variant_label: (chosen.display_name || chosen.name || baseName(selected)).toString(),
            display_name: (chosen.display_name || chosen.name || baseName(selected)).toString(),
            icon_url: chosen.icon_url ?? selected.icon_url ?? null,
            reward_class: chosen.reward_class ?? null,
            special_acquisition: specialAcquisition,
            warnings: chosen.warnings ?? [],
          });
        }}
      >
        Use selected variant
      </button>
    </div>
  );

  return (
    <Modal open={open} onClose={onClose} title={title} eyebrow="Game Catalog · Canonical selection" size="lg" footer={footer}>
      <div className="esel">
        <div className="canon-toolbar">
          <div className="canon-search">
            <Icon name="search" size={14} />
            <input
              className="input"
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search name or exact raw ID (e.g. 11041004)"
              aria-label="Search canonical catalog"
              data-autofocus
            />
          </div>
          <select className="input" value={category} onChange={(e) => setCategory(e.target.value)} aria-label="Filter category">
            {categories.map(([id, label]) => (
              <option key={id} value={id}>{label}</option>
            ))}
          </select>
        </div>
        <div className="canon-chips" role="group" aria-label="Quick categories">
          {categories.slice(0, 6).map(([id, label]) => (
            <button key={id} type="button" className="canon-chip" aria-pressed={category === id} onClick={() => setCategory(id)}>
              {label}
            </button>
          ))}
        </div>
        {error ? <div className="inline-alert warn" role="alert">Could not load catalog: {error.message}</div> : null}
        {!error && loading ? <span className="canon-muted">Loading canonical entities…</span> : null}
        {!error && !loading && entities.length === 0 ? (
          <span className="canon-muted">No canonical entities matched. Try a name or an exact raw item ID.</span>
        ) : null}
        <ul className="esel-list" aria-label="Canonical catalog results">
          {entities.map((e) => {
            const gv = grantableVariants(e);
            return (
              <li key={e.id}>
                <button type="button" aria-pressed={selected?.id === e.id} onClick={() => { setSelected(e); setTouched(false); }}>
                  <EntityThumb iconUrl={e.icon_url} name={baseName(e)} rarity={e.rarity} size="sm" tall={e.category === 'characters'} />
                  <span style={{ flex: 1, minWidth: 0 }}>
                    <span style={{ display: 'block', fontWeight: 600 }}>{baseName(e)}</span>
                    <span className="canon-muted">
                      {titleCategory(e)} · {gv.length} grantable variant{gv.length === 1 ? '' : 's'}
                      {e.character_id ? ` · character #${e.character_id}` : ''}
                    </span>
                  </span>
                  <RarityTag rarity={e.rarity} />
                </button>
              </li>
            );
          })}
        </ul>
        <span className="canon-muted">
          {loading ? 'Searching…' : `${fmtNumber(entities.length)} of ${fmtNumber(total)} canonical entities shown`}
          {matchedVariant ? ` · raw ID match narrowed to variant ${matchedVariant}` : ''}
        </span>

        {selected ? (
          <div className="canon-section" aria-label="Selected canonical entity">
            <div className="esel-selected">
              <EntityThumb iconUrl={selected.icon_url} name={baseName(selected)} rarity={selected.rarity} size="lg" tall={selected.category === 'characters'} />
              <div style={{ flex: 1, minWidth: 0 }}>
                <div className="canon-name">{baseName(selected)}</div>
                <div className="canon-muted">{titleCategory(selected)} · entity {selected.id}</div>
                {selected.character_id ? (
                  <div className="canon-muted">Acquisition: {selected.acquisition?.mechanism ?? 'not configured'} · character #{selected.character_id}</div>
                ) : null}
                {selected.summary ? <div className="canon-muted" style={{ marginTop: 4 }}>{selected.summary}</div> : null}
              </div>
            </div>
            {variants.length === 0 ? (
              <p className="canon-muted" role="alert">
                This record has no verified grantable variant. It cannot be dispatched through Sparrow Post.
              </p>
            ) : (
              <>
                <div className="esel-fields">
                  <label>
                    Rarity
                    <select
                      value={rarity ?? ''}
                      onChange={(e) => { setRarity(e.target.value ? Number(e.target.value) : null); setTouched(true); }}
                    >
                      {rarityOptions.map((r) => (
                        <option key={r} value={r}>Rarity {r}</option>
                      ))}
                    </select>
                  </label>
                  <label>
                    {levelOptions.length > 0 ? 'Drop / equipment level' : 'Level'}
                    <select
                      value={level ?? ''}
                      disabled={levelOptions.length === 0}
                      onChange={(e) => { setLevel(e.target.value ? Number(e.target.value) : null); setTouched(true); }}
                    >
                      {levelOptions.length === 0 ? <option value="">Not applicable</option> : null}
                      {levelOptions.map((l) => (
                        <option key={l} value={l}>Level {l}</option>
                      ))}
                    </select>
                  </label>
                  <label>
                    Quantity
                    <input
                      type="number"
                      min={1}
                      max={specialAcquisition ? 1 : maxCount}
                      value={count}
                      disabled={specialAcquisition}
                      onChange={(e) => setCount(Math.max(1, Math.floor(Number(e.target.value) || 1)))}
                    />
                  </label>
                </div>
                <div className="esel-variant-meta">
                  <span className="status-token is-info">Only authored rarity/level combinations are listed</span>
                  {specialAcquisition ? <span className="status-token is-warning">Character acquisition item · quantity locked to 1</span> : null}
                  {touched && !validCount ? <span className="status-token is-error">Invalid quantity</span> : null}
                </div>
                {matchingVariants.length > 1 ? (
                  <div className="canon-variants" role="group" aria-label="Matching variants">
                    {matchingVariants.map((v) => (
                      <button
                        key={text(v.item_id)}
                        type="button"
                        className={cx('canon-variant', `rarity-${rarityTone(v.rarity)}`)}
                        aria-pressed={text(v.item_id) === text(chosen?.item_id)}
                        onClick={() => setVariantId(text(v.item_id))}
                      >
                        <strong>{(v.display_name || v.name || baseName(selected)).toString()}</strong>
                        <small>{`Raw ${text(v.item_id)}`}</small>
                        <small>{v.slot_label || v.subtype || v.reward_class || 'Variant'}</small>
                      </button>
                    ))}
                  </div>
                ) : null}
                {chosen ? (
                  <div className="canon-section">
                    <h4>Exact selected variant</h4>
                    <div className="canon-detail-head">
                      <EntityThumb iconUrl={chosen.icon_url ?? selected.icon_url} name={baseName(selected)} rarity={chosen.rarity} size="lg" />
                      <div style={{ flex: 1, minWidth: 0 }}>
                        <div className="canon-name">{(chosen.display_name || chosen.name || baseName(selected)).toString()}</div>
                        <div className="esel-variant-meta">
                          <RarityTag rarity={chosen.rarity} />
                          {chosen.equipment_level !== null && chosen.equipment_level !== undefined ? <span>Level {chosen.equipment_level}</span> : null}
                          {chosen.slot_label ? <span>{chosen.slot_label}</span> : null}
                          {chosen.reward_class ? <span>{chosen.reward_class.replace(/_/g, ' ')}</span> : null}
                        </div>
                        <div className="canon-muted">Technical item ID: <span className="mono">{text(chosen.item_id)}</span>{chosen.variant_id ? ` · variant ${chosen.variant_id}` : ''}</div>
                        {(chosen.description_resolved || chosen.description || chosen.description_preview) ? (
                          <p className="canon-desc" style={{ marginTop: 6 }}>{chosen.description_resolved || chosen.description || chosen.description_preview}</p>
                        ) : (
                          <p className="canon-muted">No authored description is available for this variant.</p>
                        )}
                        {(chosen.warnings ?? []).length > 0 ? (
                          <ul className="canon-muted" style={{ margin: '6px 0 0', paddingLeft: 18 }}>
                            {(chosen.warnings ?? []).map((w) => <li key={w}>{w}</li>)}
                          </ul>
                        ) : null}
                      </div>
                    </div>
                  </div>
                ) : null}
              </>
            )}
          </div>
        ) : null}
      </div>
    </Modal>
  );
}

export function titleCategory(e: EntityRecord): string {
  if (e.kind === 'implement_set') return 'Equipment set';
  if (e.kind === 'implement_piece') return 'Implement piece';
  if (e.kind === 'epiphany') return 'Epiphany';
  if (e.kind === 'character') return 'Character';
  return (e.category || e.kind || 'item').replace(/_/g, ' ').replace(/^\w/, (c) => c.toUpperCase());
}

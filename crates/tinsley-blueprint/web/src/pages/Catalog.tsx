import { useEffect, useMemo, useState } from 'react';
import { api, toApiError } from '../api';
import type { ApiError } from '../api';
import { useDebounced } from '../hooks';
import { cx, fmtNumber, text, toNum } from '../format';
import { navigate } from '../router';
import type { Route } from '../router';
import { Icon } from '../components/Icons';
import { Modal } from '../components/Modal';
import {
  EntityThumb,
  RarityTag,
  titleCategory,
  statRows,
} from '../components/EntitySelector';
import type { EntityRecord, EntityVariant } from '../components/EntitySelector';
import { PageHeader, Segmented } from '../components/ui';

const PAGE_SIZE = 48;
const CATEGORIES = [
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
] as const;

interface ListResponse {
  total?: number;
  entities?: EntityRecord[];
  counts?: Record<string, unknown>;
  raw_record_count?: number;
  canonical_entity_count?: number;
  schema?: number;
  matched_variant?: string | null;
}

interface RawResponse {
  raw?: Record<string, unknown>;
  entity?: EntityRecord | null;
  variant?: EntityVariant | null;
}

function baseName(e: EntityRecord): string {
  return (e.display_name || e.name || `Item #${e.id}`).toString();
}

function variantName(e: EntityRecord, v: EntityVariant): string {
  return (v.display_name || v.name || baseName(e)).toString();
}

function cleanSummary(s: string | null | undefined): string {
  return (s ?? '').replace(/\s+/g, ' ').trim();
}

function entityPrefill(e: EntityRecord, v: EntityVariant, count = 1) {
  return {
    item_id: text(v.item_id),
    count,
    entity_id: e.id,
    rarity: toNum(v.rarity),
    equipment_level: toNum(v.equipment_level),
    variant_label: variantName(e, v),
    display_name: variantName(e, v),
    icon_url: v.icon_url ?? e.icon_url ?? null,
  };
}

function prepareInSparrow(attachments: unknown[], note?: string) {
  try {
    window.sessionStorage.setItem(
      'bp.sparrow.prefill',
      JSON.stringify({ attachments, note: note ?? '', ts: Date.now() }),
    );
  } catch {
    /* storage unavailable */
  }
  navigate('/sparrow');
}

export function CatalogPage({ route }: { route: Route }) {
  const [mode, setMode] = useState<'canonical' | 'technical'>('canonical');
  const [query, setQuery] = useState('');
  const debounced = useDebounced(query.trim(), 280);
  const [category, setCategory] = useState('');
  const [implMode, setImplMode] = useState<'pieces' | 'sets'>('pieces');
  const [rarity, setRarityFilter] = useState('');
  const [sort, setSort] = useState<'name' | 'rarity' | 'id'>('name');
  const [offset, setOffset] = useState(0);
  const [data, setData] = useState<ListResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<ApiError | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<EntityRecord | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<ApiError | null>(null);
  const [variantId, setVariantId] = useState<string | null>(null);
  const [hoverId, setHoverId] = useState<string | null>(null);
  const [rawId, setRawId] = useState('');
  const [rawResult, setRawResult] = useState<RawResponse | null>(null);
  const [rawError, setRawError] = useState<ApiError | null>(null);
  const [rawIndex, setRawIndex] = useState<Record<string, unknown> | null>(null);
  const [setRarity, setSetRarity] = useState<number | null>(null);
  const [setLevel, setSetLevel] = useState<number | null>(null);
  const [setResolve, setSetResolve] = useState<Record<string, unknown> | null>(null);
  const [setErrors, setSetErrors] = useState<string[]>([]);

  const kindFilter = category === 'implements' ? (implMode === 'sets' ? 'implement_set' : 'implement_piece') : '';

  useEffect(() => {
    setOffset(0);
  }, [debounced, category, kindFilter, rarity, sort]);

  useEffect(() => {
    if (mode !== 'canonical') return;
    let cancelled = false;
    const ctrl = new AbortController();
    setLoading(true);
    setError(null);
    const params = new URLSearchParams();
    if (debounced) params.set('q', debounced);
    if (category) params.set('category', category);
    if (kindFilter) params.set('kind', kindFilter);
    if (rarity) params.set('rarity', rarity);
    params.set('sort', sort);
    params.set('limit', String(PAGE_SIZE));
    params.set('offset', String(offset));
    api<ListResponse>(`/api/catalog/entities?${params.toString()}`, { signal: ctrl.signal })
      .then((res) => {
        if (!cancelled) setData(res);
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
  }, [mode, debounced, category, kindFilter, rarity, sort, offset]);

  useEffect(() => {
    if (mode !== 'technical' || rawIndex) return;
    api<Record<string, unknown>>('/api/catalog/raw')
      .then(setRawIndex)
      .catch(() => setRawIndex({}));
  }, [mode, rawIndex]);

  // Deep link #/catalog/item/<raw id> resolves via raw lookup and opens entity.
  useEffect(() => {
    if (route.path[0] !== 'item' || !route.path[1]) return;
    const id = route.path[1];
    setRawId(id);
    api<RawResponse>(`/api/catalog/raw/${encodeURIComponent(id)}`)
      .then((r) => {
        setRawResult(r);
        if (r.entity) {
          setSelectedId(r.entity.id);
          if (r.variant) setVariantId(text(r.variant.item_id));
        }
      })
      .catch(() => {});
  }, [route.path]);

  useEffect(() => {
    if (!selectedId) {
      setDetail(null);
      return;
    }
    let cancelled = false;
    setDetailLoading(true);
    setDetailError(null);
    api<EntityRecord>(`/api/catalog/entities/${encodeURIComponent(selectedId)}`)
      .then((res) => {
        if (cancelled) return;
        setDetail(res);
        const grantable = (res.variants ?? []).filter((v) => v.grantable);
        if (!grantable.some((v) => text(v.item_id) === variantId)) {
          setVariantId(grantable[0] ? text(grantable[0].item_id) : (res.variants?.[0] ? text(res.variants[0].item_id) : null));
        }
        setSetResolve(null);
        setSetErrors([]);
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedId]);

  const entitiesMap = useMemo(() => {
    const m = new Map<string, EntityRecord>();
    for (const e of data?.entities ?? []) m.set(e.id, e);
    if (detail) m.set(detail.id, detail);
    return m;
  }, [data, detail]);

  const variants = useMemo(() => (detail?.variants ?? []).filter((v) => v.grantable), [detail]);
  const chosen = useMemo(() => {
    const pool = variants.length > 0 ? variants : detail?.variants ?? [];
    return pool.find((v) => text(v.item_id) === variantId) ?? pool[0] ?? null;
  }, [variants, detail, variantId]);

  const rarityOptions = useMemo(() => {
    const set = new Set<number>();
    for (const v of variants) {
      const r = toNum(v.rarity);
      if (r !== null) set.add(r);
    }
    return Array.from(set).sort((a, b) => a - b);
  }, [variants]);
  const levelOptions = useMemo(() => {
    const set = new Set<number>();
    for (const v of variants) {
      const l = toNum(v.equipment_level);
      if (l !== null) set.add(l);
    }
    return Array.from(set).sort((a, b) => a - b);
  }, [variants]);

  // Set attachment resolution via backend (only valid combinations returned).
  const resolveSet = async () => {
    if (!detail || detail.kind !== 'implement_set') return;
    setSetErrors([]);
    setSetResolve(null);
    try {
      const res = await api<Record<string, unknown>>('/api/catalog/sets/resolve', {
        method: 'POST',
        body: { entity_id: detail.id, rarity: setRarity, equipment_level: setLevel },
      });
      setSetResolve(res);
      const errs = Array.isArray(res.errors) ? (res.errors as unknown[]).map(String) : [];
      if (res.ok !== true) setSetErrors(errs.length ? errs : ['This selection is not available for every piece.']);
    } catch (e) {
      setSetErrors([toApiError(e).message]);
    }
  };

  const total = data?.total ?? 0;
  const counts = (data?.counts ?? {}) as Record<string, unknown>;
  const canonicalCount = toNum(data?.canonical_entity_count ?? counts.canonical_entities) ?? 0;
  const rawCount = toNum(data?.raw_record_count ?? counts.raw_catalog_records) ?? 0;

  const lookupRaw = async () => {
    const id = rawId.trim();
    if (!id) return;
    setRawError(null);
    setRawResult(null);
    try {
      const res = await api<RawResponse>(`/api/catalog/raw/${encodeURIComponent(id)}`);
      setRawResult(res);
    } catch (e) {
      setRawError(toApiError(e));
    }
  };

  const openEntity = (id: string) => {
    setSelectedId(id);
    setVariantId(null);
  };

  const list = data?.entities ?? [];
  const technicalUnresolved = (rawIndex?.unresolved ?? {}) as Record<string, unknown>;
  const technicalCorrections = Array.isArray(rawIndex?.corrections) ? (rawIndex?.corrections as unknown[]) : [];

  return (
    <div className="catalog-page gw-page canon-page">
      <PageHeader
        eyebrow="World"
        title="Game Catalog"
        description="Canonical characters, Epiphanies, Implements and items — grouped only from authored relationships, with every raw record preserved."
        meta={
          <span className="canon-counts">
            {fmtNumber(canonicalCount, true)} canonical entities · {fmtNumber(rawCount, true)} raw records
          </span>
        }
      />

      <div className="canon-tabs">
        <Segmented
          ariaLabel="Catalog view"
          value={mode}
          onChange={(v) => setMode(v)}
          options={[
            { value: 'canonical', label: 'Canonical catalog', icon: 'grid' },
            { value: 'technical', label: 'Technical & raw records', icon: 'terminal' },
          ]}
        />
      </div>

      {mode === 'canonical' ? (
        <>
          <div className="canon-toolbar">
            <div className="canon-search">
              <Icon name="search" size={15} />
              <input
                className="input"
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search canonical name or raw ID (e.g. 11041004, 72400006)"
                aria-label="Search canonical catalog"
              />
            </div>
            <select className="input" value={rarity} onChange={(e) => setRarityFilter(e.target.value)} aria-label="Filter rarity">
              <option value="">Any rarity</option>
              {[1, 2, 3, 4, 5].map((r) => (
                <option key={r} value={r}>Rarity {r}</option>
              ))}
            </select>
            <select className="input" value={sort} onChange={(e) => setSort(e.target.value as 'name' | 'rarity' | 'id')} aria-label="Sort">
              <option value="name">Sort: Name</option>
              <option value="rarity">Sort: Rarity</option>
              <option value="id">Sort: Entity ID</option>
            </select>
          </div>
          <div className="canon-chips" role="group" aria-label="Catalog categories">
            {CATEGORIES.map(([id, label]) => (
              <button
                key={id}
                type="button"
                className="canon-chip"
                aria-pressed={category === id}
                onClick={() => {
                  setCategory(id);
                  if (id !== 'implements') setImplMode('pieces');
                }}
              >
                {label}
              </button>
            ))}
          </div>
          {category === 'implements' ? (
            <div className="canon-toolbar">
              <Segmented
                ariaLabel="Implements browsing mode"
                value={implMode}
                onChange={(v) => setImplMode(v)}
                options={[
                  { value: 'pieces', label: 'Pieces', icon: 'shield' },
                  { value: 'sets', label: 'Sets', icon: 'layers' },
                ]}
              />
              <span className="canon-muted">
                {implMode === 'sets'
                  ? 'Browse verified equipment sets and send a complete set to Sparrow Post.'
                  : 'Browse individual equipment pieces; each piece links to its authored set.'}
              </span>
            </div>
          ) : null}

          {error ? (
            <div className="inline-alert warn" role="alert">
              Could not load the canonical catalog: {error.message}
            </div>
          ) : null}
          {loading && list.length === 0 ? <span className="canon-muted">Loading canonical entities…</span> : null}
          {!error && !loading && list.length === 0 ? (
            <div className="canon-section">
              <p className="canon-muted" style={{ margin: 0 }}>
                No canonical entities matched. Try a different name, category or raw item ID.
              </p>
            </div>
          ) : null}

          <div className="canon-grid" aria-busy={loading}>
            {list.map((e) => {
              const gv = (e.variants ?? []).filter((v) => v.grantable);
              const summary = cleanSummary(e.summary);
              const isEpiphany = e.kind === 'epiphany';
              const showPop = isEpiphany && hoverId === e.id;
              const first = gv[0] ?? e.variants?.[0];
              return (
                <div
                  key={e.id}
                  className={cx('eph-hover-card', `rarity-${toNum(e.rarity) ?? 0}`)}
                  onMouseEnter={() => isEpiphany && setHoverId(e.id)}
                  onMouseLeave={() => isEpiphany && setHoverId((cur) => (cur === e.id ? null : cur))}
                >
                  <button
                    type="button"
                    className={cx('canon-card', `rarity-${toNum(e.rarity) ?? 0}`)}
                    onClick={() => openEntity(e.id)}
                    onFocus={() => isEpiphany && setHoverId(e.id)}
                    onBlur={() => isEpiphany && setHoverId((cur) => (cur === e.id ? null : cur))}
                    aria-label={`Open ${baseName(e)} details`}
                  >
                    <span className="canon-card-head">
                      <EntityThumb
                        iconUrl={e.icon_url}
                        name={baseName(e)}
                        rarity={e.rarity}
                        tall={e.category === 'characters'}
                      />
                      <span style={{ flex: 1, minWidth: 0 }}>
                        <span className="canon-name" style={{ display: 'block' }}>{baseName(e)}</span>
                        <span className="canon-sub" style={{ display: 'block' }}>
                          {titleCategory(e)}
                          {e.subtitle ? ` · ${e.subtitle}` : ''}
                        </span>
                      </span>
                      <RarityTag rarity={e.rarity} />
                    </span>
                    {summary ? <span className="canon-summary">{summary}</span> : null}
                    <span className="canon-card-foot">
                      <span>
                        {e.kind === 'implement_set'
                          ? `${e.pieces?.length ?? 0} pieces`
                          : `${gv.length || (e.variants ?? []).length} variant${(gv.length || (e.variants ?? []).length) === 1 ? '' : 's'}`}
                      </span>
                      <span className="mono">{e.character_id ? `#${e.character_id}` : e.id}</span>
                    </span>
                  </button>
                  {showPop && first ? (
                    <div className="eph-pop" role="tooltip">
                      <strong>Epiphany details</strong>
                      {cleanSummary(first.description_resolved || first.description_preview || first.description) ? (
                        <p style={{ margin: '0 0 4px' }}>{cleanSummary(first.description_resolved || first.description_preview || first.description)}</p>
                      ) : (
                        <p style={{ margin: '0 0 4px' }}>No authored effect text for this variant.</p>
                      )}
                      <div>Rarity variants: {Array.from(new Set((e.variants ?? []).map((v) => toNum(v.rarity)).filter((n): n is number => n !== null))).sort().join(', ') || '—'}</div>
                      {first.drop_level || first.equipment_level ? <div>Level: {first.drop_level ?? first.equipment_level}</div> : null}
                      {statRows(first).slice(0, 3).map((s, i) => (
                        <div key={`${s.label}-${i}`}>{s.label}: {s.value}</div>
                      ))}
                      <div className="canon-muted" style={{ marginTop: 4 }}>Click to open full details and variant selector.</div>
                    </div>
                  ) : null}
                </div>
              );
            })}
          </div>

          <div className="canon-pagination">
            <span className="canon-counts">
              Showing {list.length === 0 ? 0 : offset + 1}–{Math.min(offset + list.length, total)} of {fmtNumber(total, true)}
              {debounced ? ` · search "${debounced}"` : ''}
            </span>
            <div className="canon-actions">
              <button type="button" className="btn btn-ghost" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - PAGE_SIZE))}>
                Previous
              </button>
              <button type="button" className="btn btn-ghost" disabled={offset + PAGE_SIZE >= total} onClick={() => setOffset(offset + PAGE_SIZE)}>
                Next
              </button>
            </div>
          </div>
        </>
      ) : (
        <div className="canon-detail">
          <div className="canon-section">
            <h4>Raw record lookup</h4>
            <div className="canon-toolbar">
              <div className="canon-search">
                <Icon name="search" size={15} />
                <input
                  className="input"
                  value={rawId}
                  onChange={(e) => setRawId(e.target.value)}
                  onKeyDown={(e) => e.key === 'Enter' && void lookupRaw()}
                  placeholder="Enter an exact raw item ID (e.g. 72405065)"
                  aria-label="Raw item ID"
                />
              </div>
              <button type="button" className="btn btn-primary" onClick={() => void lookupRaw()}>Inspect raw record</button>
            </div>
            {rawError ? <p className="canon-muted" role="alert">Raw record lookup failed: {rawError.message}</p> : null}
            {rawResult ? (
              <div className="canon-detail">
                <div className="canon-actions">
                  <span className="status-token is-info">Raw ID {rawId}</span>
                  {rawResult.entity ? (
                    <button type="button" className="btn btn-ghost" onClick={() => openEntity(rawResult.entity!.id)}>
                      Open canonical entity · {baseName(rawResult.entity)}
                    </button>
                  ) : (
                    <span className="status-token is-warning">No canonical entity · unresolved raw record</span>
                  )}
                </div>
                <div className="canon-table-wrap">
                  <pre className="canon-desc" style={{ margin: 0, fontSize: 11.5 }}>{JSON.stringify(rawResult.raw ?? {}, null, 2)}</pre>
                </div>
                {rawResult.variant ? (
                  <div className="canon-section">
                    <h4>Variant relationship</h4>
                    <dl className="canon-kv">
                      <dt>Variant ID</dt><dd className="mono">{text(rawResult.variant.variant_id)}</dd>
                      <dt>Record type</dt><dd>{rawResult.variant.record_type ?? '—'}</dd>
                      <dt>Reward class</dt><dd>{rawResult.variant.reward_class ?? '—'}</dd>
                      <dt>Grantable</dt><dd>{rawResult.variant.grantable ? 'Yes' : 'No'}</dd>
                      <dt>Icon resolution</dt><dd>{rawResult.variant.icon_resolution ?? '—'}</dd>
                    </dl>
                  </div>
                ) : null}
              </div>
            ) : null}
          </div>

          <div className="canon-section">
            <h4>Generated catalog provenance</h4>
            <dl className="canon-kv">
              <dt>Schema</dt><dd>{text(rawIndex?.schema ?? '—')}</dd>
              <dt>Generated by</dt><dd className="mono">{text(rawIndex?.generated_by ?? '—')}</dd>
              <dt>Canonical entities</dt><dd>{fmtNumber(toNum((counts as Record<string, unknown>).canonical_entities) ?? 0, true)}</dd>
              <dt>Raw records</dt><dd>{fmtNumber(rawCount, true)}</dd>
              <dt>Variants total</dt><dd>{fmtNumber(toNum((counts as Record<string, unknown>).variants_total) ?? 0, true)}</dd>
              <dt>Icon corrections</dt><dd>{fmtNumber(technicalCorrections.length, true)}</dd>
              <dt>Unresolved raw records</dt><dd>{fmtNumber(Object.keys(technicalUnresolved).length, true)}</dd>
            </dl>
          </div>

          {technicalCorrections.length > 0 ? (
            <div className="canon-section">
              <h4>Artwork mapping corrections (before / after)</h4>
              <div className="canon-table-wrap">
                <table className="canon-raw-table">
                  <thead>
                    <tr>
                      <th>Entity</th>
                      <th>Raw variant</th>
                      <th>Before</th>
                      <th>After</th>
                      <th>Evidence</th>
                    </tr>
                  </thead>
                  <tbody>
                    {technicalCorrections.map((c, i) => {
                      const rec = (c ?? {}) as Record<string, unknown>;
                      return (
                        <tr key={i}>
                          <td>{text(rec.entity_name ?? rec.entity ?? '—')}</td>
                          <td className="mono">{text(rec.item_id ?? rec.variant_id ?? '—')}</td>
                          <td className="mono">{text(rec.before_icon ?? rec.icon_before ?? '—')}</td>
                          <td className="mono">{text(rec.after_icon ?? rec.icon_after ?? rec.icon ?? '—')}</td>
                          <td>{text(rec.evidence ?? rec.reason ?? rec.rule ?? 'authored sibling consensus')}</td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>
          ) : null}

          <div className="canon-section">
            <h4>Unresolved and ambiguous raw records</h4>
            {Object.keys(technicalUnresolved).length === 0 ? (
              <p className="canon-muted" style={{ margin: 0 }}>No unresolved raw records are reported in this dataset.</p>
            ) : (
              <div className="canon-table-wrap">
                <table className="canon-raw-table">
                  <thead>
                    <tr><th>Raw ID</th><th>Reason / record</th></tr>
                  </thead>
                  <tbody>
                    {Object.entries(technicalUnresolved).slice(0, 100).map(([id, rec]) => (
                      <tr key={id}>
                        <td className="mono">{id}</td>
                        <td className="mono" style={{ fontSize: 11 }}>{typeof rec === 'string' ? rec : JSON.stringify(rec)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            <p className="canon-muted" style={{ marginTop: 8 }}>
              Unresolved records remain visible here and are never grantable through Sparrow Post. Raw lookup accepts any underlying item ID and resolves its canonical entity and variant.
            </p>
          </div>
        </div>
      )}

      <Modal
        open={selectedId !== null}
        onClose={() => { setSelectedId(null); setDetail(null); setVariantId(null); }}
        title={detail ? baseName(detail) : 'Catalog entity'}
        eyebrow={detail ? `${titleCategory(detail)} · ${detail.id}` : 'Canonical entity'}
        size="xl"
        footer={
          detail ? (
            <div className="canon-actions">
              <button type="button" className="btn btn-ghost" onClick={() => { setSelectedId(null); setDetail(null); setVariantId(null); }}>Close</button>
              {detail.kind === 'implement_set' ? null : detail.kind === 'character' ? (
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={!(detail.acquisition?.item_ids ?? []).length}
                  onClick={() => {
                    const itemId = detail.acquisition?.item_ids?.[0];
                    if (!itemId) return;
                    prepareInSparrow([
                      {
                        item_id: itemId,
                        count: 1,
                        entity_id: detail.id,
                        variant_label: baseName(detail),
                        display_name: baseName(detail),
                      },
                    ], `Character acquisition item for ${baseName(detail)} (quantity locked to 1)`);
                  }}
                >
                  <Icon name="send" size={14} /> Prepare character in Sparrow Post
                </button>
              ) : chosen && chosen.grantable ? (
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => prepareInSparrow([entityPrefill(detail, chosen)], `Selected variant ${variantName(detail, chosen)}`)}
                >
                  <Icon name="send" size={14} /> Prepare in Sparrow Post
                </button>
              ) : null}
            </div>
          ) : null
        }
      >
        {detailLoading ? <p className="canon-muted">Loading entity details…</p> : null}
        {detailError ? <p className="canon-muted" role="alert">Could not load details: {detailError.message}</p> : null}
        {detail ? (
          <div className="canon-detail">
            <div className="canon-detail-head">
              <div className={cx('canon-detail-icon', `rarity-${toNum(detail.rarity) ?? 0}`)}>
                <EntityThumb iconUrl={detail.icon_url} name={baseName(detail)} rarity={detail.rarity} size="lg" tall={detail.category === 'characters'} />
              </div>
              <div style={{ flex: 1, minWidth: 220 }}>
                <div className="canon-name" style={{ fontSize: 17 }}>{baseName(detail)}</div>
                <div className="canon-badges" style={{ marginTop: 6 }}>
                  <RarityTag rarity={detail.rarity} />
                  <span className="status-token is-info">{titleCategory(detail)}</span>
                  {detail.unresolved ? <span className="status-token is-warning">Fallback/placeholder name</span> : null}
                  {detail.variants.some((v) => v.icon_resolution === 'sibling_consensus') ? (
                    <span className="status-token is-warning" title="Raw icon path retained in technical details">Artwork corrected from canonical siblings</span>
                  ) : null}
                </div>
                {detail.subtitle ? <p className="canon-muted" style={{ margin: '8px 0 0' }}>{detail.subtitle}</p> : null}
                {detail.kind === 'character' ? (
                  <dl className="canon-kv" style={{ marginTop: 8 }}>
                    <dt>Character ID</dt><dd className="mono">{detail.character_id}</dd>
                    <dt>Acquisition</dt><dd>{detail.acquisition?.mechanism ?? 'not configured'}</dd>
                    <dt>Acquisition item IDs</dt><dd className="mono">{(detail.acquisition?.item_ids ?? []).join(', ') || '—'}</dd>
                    <dt>Duplicate ownership</dt><dd>{detail.acquisition?.duplicate_policy ?? 'not documented'}</dd>
                  </dl>
                ) : null}
              </div>
            </div>

            {detail.kind === 'implement_set' ? (
              <div className="canon-section">
                <h4>Equipment set</h4>
                <p className="canon-desc" style={{ marginTop: 0 }}>{cleanSummary(detail.summary) || 'No set summary is authored for this set.'}</p>
                <div className="canon-table-wrap">
                  <table className="canon-raw-table">
                    <thead>
                      <tr><th>Piece entity</th><th>Slot</th><th>Variants</th></tr>
                    </thead>
                    <tbody>
                      {(detail.pieces ?? []).map((pid) => {
                        const piece = entitiesMap.get(pid);
                        const first = piece?.variants?.[0];
                        return (
                          <tr key={pid}>
                            <td>
                              <button type="button" className="btn btn-ghost" onClick={() => openEntity(pid)}>
                                {piece ? baseName(piece) : pid}
                              </button>
                            </td>
                            <td>{first?.slot_label ?? '—'}</td>
                            <td>{piece?.variants?.length ?? '—'}</td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
                <div className="esel-fields" style={{ marginTop: 10 }}>
                  <label>
                    Set rarity
                    <select
                      value={setRarity ?? ''}
                      onChange={(e) => setSetRarity(e.target.value ? Number(e.target.value) : null)}
                    >
                      <option value="">Any rarity (one variant per piece)</option>
                      {[1, 2, 3, 4, 5].map((r) => <option key={r} value={r}>Rarity {r}</option>)}
                    </select>
                  </label>
                  <label>
                    Equipment level
                    <select
                      value={setLevel ?? ''}
                      onChange={(e) => setSetLevel(e.target.value ? Number(e.target.value) : null)}
                    >
                      <option value="">Any level</option>
                      {[10, 20, 30, 40, 50, 60, 70, 80].map((l) => <option key={l} value={l}>Level {l}</option>)}
                    </select>
                  </label>
                </div>
                <div className="canon-actions" style={{ marginTop: 8 }}>
                  <button type="button" className="btn btn-ghost" onClick={() => void resolveSet()}>Resolve full set</button>
                  {setResolve && setResolve.ok === true ? (
                    <button
                      type="button"
                      className="btn btn-primary"
                      onClick={() => {
                        const atts = Array.isArray(setResolve.attachments) ? (setResolve.attachments as Record<string, unknown>[]) : [];
                        const prepared = atts.map((a) => ({
                          item_id: a.item_id,
                          count: 1,
                          entity_id: a.piece_entity_id,
                          rarity: a.rarity,
                          equipment_level: a.equipment_level,
                          variant_label: a.display_name,
                          display_name: a.display_name,
                          icon_url: a.icon_url,
                        }));
                        prepareInSparrow(prepared, `Full set: ${baseName(detail)} — ${prepared.length} pieces resolved individually`);
                      }}
                    >
                      <Icon name="send" size={14} /> Prepare full set in Sparrow Post
                    </button>
                  ) : null}
                  <span className="canon-send-note">Every piece is resolved to its own authored variant before dispatch; incompatible selections list errors instead of substituting pieces.</span>
                </div>
                {setErrors.length > 0 ? (
                  <ul className="canon-muted" role="alert" style={{ marginTop: 8 }}>
                    {setErrors.map((e) => <li key={e}>{e}</li>)}
                  </ul>
                ) : null}
                {setResolve && setResolve.ok === true && Array.isArray(setResolve.attachments) ? (
                  <div className="canon-variants" style={{ marginTop: 8 }}>
                    {(setResolve.attachments as Record<string, unknown>[]).map((a, i) => (
                      <div className="canon-variant" key={i}>
                        <strong>{text(a.display_name)}</strong>
                        <small>Raw {text(a.item_id)} · Rarity {text(a.rarity)} · Lv {text(a.equipment_level)}</small>
                        <small>{text(a.slot_label ?? '')}</small>
                      </div>
                    ))}
                  </div>
                ) : null}
              </div>
            ) : null}

            {chosen ? (
              <>
                {variants.length > 0 ? (
                  <div className="canon-section">
                    <h4>Variants ({variants.length})</h4>
                    <div className="canon-variants" role="group" aria-label="Grantable variants">
                      {variants.map((v) => (
                        <button
                          key={text(v.item_id)}
                          type="button"
                          className={cx('canon-variant', `rarity-${toNum(v.rarity) ?? 0}`)}
                          aria-pressed={text(v.item_id) === text(chosen.item_id)}
                          onClick={() => setVariantId(text(v.item_id))}
                        >
                          <strong>{variantName(detail, v)}</strong>
                          <small>Rarity {v.rarity ?? '—'}{v.equipment_level !== null && v.equipment_level !== undefined ? ` · Lv ${v.equipment_level}` : ''}{v.slot_label ? ` · ${v.slot_label}` : ''}</small>
                          <small className="mono">Raw {text(v.item_id)}</small>
                        </button>
                      ))}
                    </div>
                    <div className="canon-muted" style={{ marginTop: 6 }}>
                      Rarity options present: {rarityOptions.map((r) => `R${r}`).join(', ') || '—'}
                      {levelOptions.length > 0 ? ` · Equipment levels: ${levelOptions.join(', ')}` : ''}
                    </div>
                  </div>
                ) : (
                  <div className="canon-section">
                    <p className="canon-muted" style={{ margin: 0 }}>
                      This entity has no grantable variant; it is retained for inspection and cannot be sent as a reward.
                    </p>
                  </div>
                )}

                <div className="canon-section">
                  <h4>Selected variant · {variantName(detail, chosen)}</h4>
                  <div className="canon-detail-head" style={{ marginBottom: 8 }}>
                    <EntityThumb iconUrl={chosen.icon_url ?? detail.icon_url} name={variantName(detail, chosen)} rarity={chosen.rarity} size="lg" />
                    <div style={{ flex: 1, minWidth: 200 }}>
                      <div className="canon-badges">
                        <RarityTag rarity={chosen.rarity} />
                        {chosen.equipment_level !== null && chosen.equipment_level !== undefined ? <span className="status-token is-stopped">Level {chosen.equipment_level}</span> : null}
                        {chosen.slot_label ? <span className="status-token is-stopped">{chosen.slot_label}</span> : null}
                        {chosen.drop_level !== null && chosen.drop_level !== undefined ? <span className="status-token is-stopped">Drop level {chosen.drop_level}</span> : null}
                      </div>
                      <div className="canon-muted" style={{ marginTop: 6 }}>
                        Technical ID <span className="mono">{text(chosen.item_id)}</span>
                        {chosen.reward_class ? ` · ${chosen.reward_class}` : ''}
                        {chosen.grantable ? ' · grantable' : ''}
                      </div>
                    </div>
                  </div>
                  {chosen.description_status === 'resolved' && chosen.description_resolved ? (
                    <p className="canon-desc">{chosen.description_resolved}</p>
                  ) : chosen.description_preview || chosen.description ? (
                    <>
                      <p className="canon-desc">{chosen.description_resolved || chosen.description_preview || chosen.description}</p>
                      <p className="canon-muted">Some authored placeholders remain unresolved; raw text is shown honestly without invented values.</p>
                    </>
                  ) : (
                    <p className="canon-muted">No authored description is available for this variant.</p>
                  )}
                  {statRows(chosen).length > 0 ? (
                    <dl className="canon-kv" style={{ marginTop: 8 }}>
                      {statRows(chosen).map((row, i) => (
                        <div key={`${row.label}-${i}`} style={{ display: 'contents' }}>
                          <dt>{row.label}</dt>
                          <dd className="mono">{row.value}</dd>
                        </div>
                      ))}
                    </dl>
                  ) : (
                    <p className="canon-muted" style={{ marginTop: 8 }}>No structured statistics are authored for this variant.</p>
                  )}
                  {(chosen.warnings ?? []).length > 0 ? (
                    <ul className="canon-muted" style={{ marginTop: 8 }}>
                      {(chosen.warnings ?? []).map((w) => <li key={w}>{w}</li>)}
                    </ul>
                  ) : null}
                </div>
              </>
            ) : null}

            {detail.summary && detail.kind !== 'implement_set' ? (
              <div className="canon-section">
                <h4>Summary</h4>
                <p className="canon-desc">{cleanSummary(detail.summary)}</p>
              </div>
            ) : null}

            {(detail.kind === 'epiphany' || detail.kind === 'implement_piece') && (detail.variants.find((v) => v.description_resolved)?.description_resolved) ? (
              <div className="canon-section">
                <h4>{detail.kind === 'epiphany' ? 'Epiphany effect' : 'Set effect'}</h4>
                <p className="canon-desc">{detail.variants.find((v) => v.description_resolved)?.description_resolved}</p>
              </div>
            ) : null}

            <div className="canon-section">
              <h4>Technical details</h4>
              <dl className="canon-kv">
                <dt>Canonical entity ID</dt><dd className="mono">{detail.id}</dd>
                <dt>Kind</dt><dd>{detail.kind ?? '—'}</dd>
                <dt>Raw record IDs</dt><dd className="mono">{(detail.raw_record_ids ?? []).join(', ') || '—'}</dd>
                <dt>Selected raw item ID</dt><dd className="mono">{chosen ? text(chosen.item_id) : '—'}</dd>
                <dt>Variant ID</dt><dd className="mono">{chosen?.variant_id ?? '—'}</dd>
                <dt>Description params</dt><dd className="mono">{(chosen?.description_params ?? []).join(', ') || '—'}</dd>
                <dt>Icon raw path</dt><dd className="mono">{chosen?.icon_raw_path ?? chosen?.icon ?? '—'}</dd>
                <dt>Provenance</dt><dd className="mono">{detail.provenance ? JSON.stringify(detail.provenance) : '—'}</dd>
              </dl>
              <details style={{ marginTop: 8 }}>
                <summary className="canon-muted">Raw technical object</summary>
                <pre className="canon-desc" style={{ fontSize: 11, marginTop: 6 }}>{JSON.stringify({ technical: detail.technical, variant_raw: chosen?.raw }, null, 2)}</pre>
              </details>
            </div>
          </div>
        ) : null}
      </Modal>
    </div>
  );
}

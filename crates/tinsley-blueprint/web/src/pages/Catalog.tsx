import { useEffect, useMemo, useState } from 'react';
import { api, toApiError } from '../api';
import type { ApiError } from '../api';
import { useDebounced } from '../hooks';
import { cx, fmtNumber, text, toNum } from '../format';
import { navigate } from '../router';
import type { Route } from '../router';
import { Icon } from '../components/Icons';
import type { IconName } from '../components/Icons';
import { Modal } from '../components/Modal';
import { PageHeader, Segmented } from '../components/ui';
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
  memberArtwork,
  primaryArtwork,
  rarityRangeText,
  setEffectInfo,
  variantEffectInfo,
  variantName,
} from '../components/EntityCards';
import { RarityTag } from '../components/EntitySelector';
import type { EntityRecord, EntityVariant } from '../components/EntitySelector';
import { rarityLabel, rarityTone } from '../components/CatalogBits';

const PAGE_SIZE = 48;

const CATEGORIES: { id: string; label: string; icon: IconName }[] = [
  { id: '', label: 'All items', icon: 'grid' },
  { id: 'characters', label: 'Characters', icon: 'users' },
  { id: 'epiphanies', label: 'Epiphanies', icon: 'book' },
  { id: 'implements', label: 'Implements', icon: 'shield' },
  { id: 'motives', label: 'Motives', icon: 'layers' },
  { id: 'currencies', label: 'Currencies', icon: 'coins' },
  { id: 'consumables', label: 'Consumables', icon: 'package' },
  { id: 'materials', label: 'Materials', icon: 'database' },
  { id: 'catalysts', label: 'Catalysts', icon: 'diamond' },
  { id: 'quest_items', label: 'Quest items', icon: 'scroll' },
  { id: 'other', label: 'Other', icon: 'archive' },
];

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

interface SetResolveResponse {
  ok?: boolean;
  attachments?: {
    piece_entity_id?: string;
    item_id?: string;
    variant_id?: string;
    display_name?: string;
    rarity?: number | null;
    equipment_level?: number | null;
    slot_label?: string | null;
    icon_url?: string | null;
  }[];
  errors?: string[];
}

function prepareInSparrow(attachments: unknown[], note?: string) {
  try {
    window.sessionStorage.setItem('bp.sparrow.prefill', JSON.stringify({ attachments, note: note ?? '', ts: Date.now() }));
  } catch {
    /* storage unavailable */
  }
  navigate('/sparrow');
}

function variantPrefill(e: EntityRecord, v: EntityVariant, count = 1) {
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

export function CatalogPage({ route }: { route: Route }) {
  const [mode, setMode] = useState<'canonical' | 'technical'>('canonical');
  const [query, setQuery] = useState('');
  const debounced = useDebounced(query.trim(), 280);
  const [category, setCategory] = useState('');
  const [implMode, setImplMode] = useState<'pieces' | 'sets'>('pieces');
  const [rarityFilter, setRarityFilter] = useState('');
  const [sort, setSort] = useState<'name' | 'rarity' | 'id'>('name');
  const [offset, setOffset] = useState(0);
  const [data, setData] = useState<ListResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<ApiError | null>(null);
  const [categoryCounts, setCategoryCounts] = useState<Record<string, number>>({});

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<EntityRecord | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<ApiError | null>(null);
  const [variantId, setVariantId] = useState<string | null>(null);
  const [revealedEpiphany, setRevealedEpiphany] = useState<string | null>(null);

  // Set explorer state
  const [setPieces, setSetPieces] = useState<Record<string, EntityRecord>>({});
  const [setPiecesLoading, setSetPiecesLoading] = useState(false);
  const [setRarity, setSetRarity] = useState<number | null>(null);
  const [setLevel, setSetLevel] = useState<number | null>(null);
  const [setResolve, setSetResolve] = useState<SetResolveResponse | null>(null);
  const [setResolving, setSetResolving] = useState(false);
  const [setErrors, setSetErrors] = useState<string[]>([]);

  const [rawId, setRawId] = useState('');
  const [rawResult, setRawResult] = useState<RawResponse | null>(null);
  const [rawError, setRawError] = useState<ApiError | null>(null);
  const [rawIndex, setRawIndex] = useState<Record<string, unknown> | null>(null);

  const kindFilter = category === 'implements' ? (implMode === 'sets' ? 'implement_set' : 'implement_piece') : '';

  useEffect(() => {
    setOffset(0);
    setRevealedEpiphany(null);
  }, [debounced, category, kindFilter, rarityFilter, sort, mode]);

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
    if (rarityFilter) params.set('rarity', rarityFilter);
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
  }, [mode, debounced, category, kindFilter, rarityFilter, sort, offset]);

  // Per-category totals for the approved category rail.
  useEffect(() => {
    if (mode !== 'canonical') return;
    let cancelled = false;
    void Promise.all(
      CATEGORIES.map(async (c) => {
        try {
          const params = new URLSearchParams({ limit: '1' });
          if (c.id) params.set('category', c.id);
          const res = await api<{ total?: number }>(`/api/catalog/entities?${params.toString()}`);
          return [c.id, res.total ?? 0] as const;
        } catch {
          return [c.id, 0] as const;
        }
      }),
    ).then((entries) => {
      if (!cancelled) setCategoryCounts(Object.fromEntries(entries));
    });
    return () => {
      cancelled = true;
    };
  }, [mode]);

  useEffect(() => {
    if (mode !== 'technical' || rawIndex) return;
    api<Record<string, unknown>>('/api/catalog/raw')
      .then(setRawIndex)
      .catch(() => setRawIndex({}));
  }, [mode, rawIndex]);

  // Deep link #/catalog/item/<raw id> resolves via raw lookup and opens the canonical entity.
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
      setSetPieces({});
      setSetResolve(null);
      setSetErrors([]);
      return;
    }
    let cancelled = false;
    setDetailLoading(true);
    setDetailError(null);
    api<EntityRecord>(`/api/catalog/entities/${encodeURIComponent(selectedId)}`)
      .then((res) => {
        if (cancelled) return;
        setDetail(res);
        const grantable = grantableVariants(res);
        if (!grantable.some((v) => text(v.item_id) === variantId)) {
          const preferred = [...grantable].sort((a, b) => {
            const rr = (toNum(b.rarity) ?? 0) - (toNum(a.rarity) ?? 0);
            return rr !== 0 ? rr : (toNum(b.equipment_level) ?? 0) - (toNum(a.equipment_level) ?? 0);
          })[0];
          setVariantId(preferred ? text(preferred.item_id) : null);
        }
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

  // Load equipment set members whenever a set entity is opened.
  useEffect(() => {
    if (!detail || detail.kind !== 'implement_set') {
      setSetPieces({});
      return;
    }
    let cancelled = false;
    setSetPiecesLoading(true);
    setSetResolve(null);
    setSetErrors([]);
    const ids = detail.pieces ?? [];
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
      const pieceList = Object.values(map);
      if (pieceList.length === 0) return;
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
        ).filter((l) => pieceList.every((p) => grantableVariants(p).some((v) => toNum(v.rarity) === r && toNum(v.equipment_level) === l)));
        levels.sort((a, b) => b - a);
        setSetLevel(levels[0] ?? null);
      } else {
        setSetLevel(null);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [detail]);

  // Authoritative backend set resolution on rarity/level changes.
  useEffect(() => {
    if (!detail || detail.kind !== 'implement_set' || setRarity === null) return;
    let cancelled = false;
    setSetResolving(true);
    setSetErrors([]);
    api<SetResolveResponse>('/api/catalog/sets/resolve', {
      method: 'POST',
      body: { entity_id: detail.id, rarity: setRarity, equipment_level: setLevel },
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
  }, [detail, setRarity, setLevel]);

  const setPieceList = useMemo(() => (detail?.pieces ?? []).map((pid) => setPieces[pid]).filter(Boolean) as EntityRecord[], [detail, setPieces]);

  const setRarityOptions = useMemo(() => {
    if (setPieceList.length === 0) return [];
    return [1, 2, 3, 4, 5].filter((r) => setPieceList.every((p) => grantableVariants(p).some((v) => toNum(v.rarity) === r)));
  }, [setPieceList]);

  const setLevelOptions = useMemo(() => {
    if (setPieceList.length === 0 || setRarity === null) return [];
    const first = grantableVariants(setPieceList[0]).filter((v) => toNum(v.rarity) === setRarity);
    const levels = Array.from(new Set(first.map((v) => toNum(v.equipment_level)).filter((n): n is number => n !== null)));
    return levels
      .filter((l) => setPieceList.every((p) => grantableVariants(p).some((v) => toNum(v.rarity) === setRarity && toNum(v.equipment_level) === l)))
      .sort((a, b) => a - b);
  }, [setPieceList, setRarity]);

  const resolvedPieceVariants = useMemo(() => {
    if (!setResolve || setResolve.ok !== true) return [];
    const out: { piece: EntityRecord; variant: EntityVariant; attachment: NonNullable<SetResolveResponse['attachments']>[number] }[] = [];
    for (const att of setResolve.attachments ?? []) {
      const piece = att.piece_entity_id ? setPieces[att.piece_entity_id] : undefined;
      if (!piece) continue;
      const variant = (piece.variants ?? []).find((v) => text(v.item_id) === text(att.item_id));
      if (variant) out.push({ piece, variant, attachment: att });
    }
    return out;
  }, [setResolve, setPieces]);

  const combinedStats = useMemo(() => aggregateStats(resolvedPieceVariants.map((x) => x.variant)), [resolvedPieceVariants]);
  const activeSetEffect = useMemo(() => (detail?.kind === 'implement_set' ? setEffectInfo(detail) : null), [detail]);

  const chooseVariantForPiece = (piece: EntityRecord, r: number, l: number): EntityVariant | null => {
    const matches = grantableVariants(piece).filter((v) => toNum(v.rarity) === r && toNum(v.equipment_level) === l);
    return matches.length === 1 ? matches[0] : null;
  };

  const variants = useMemo(() => (detail ? grantableVariants(detail) : []), [detail]);
  const chosen = useMemo(() => {
    const pool = variants.length > 0 ? variants : detail?.variants ?? [];
    return pool.find((v) => text(v.item_id) === variantId) ?? pool[0] ?? null;
  }, [variants, detail, variantId]);
  const chosenEffect = useMemo(() => (detail && chosen ? variantEffectInfo(detail, chosen) : null), [detail, chosen]);

  const entityRarityOptions = useMemo(() => (detail ? availableRarities(detail) : []), [detail]);
  const entityLevelOptions = useMemo(() => {
    const set = new Set<number>();
    for (const v of variants) {
      const l = toNum(v.equipment_level);
      if (l !== null) set.add(l);
    }
    return Array.from(set).sort((a, b) => a - b);
  }, [variants]);

  const selectRarity = (r: number) => {
    const candidates = variants.filter((v) => toNum(v.rarity) === r);
    const levels = Array.from(new Set(candidates.map((v) => toNum(v.equipment_level)).filter((n): n is number => n !== null))).sort((a, b) => b - a);
    const currentLevel = chosen ? toNum(chosen.equipment_level) : null;
    const nextLevel = currentLevel !== null && levels.includes(currentLevel) ? currentLevel : levels[0] ?? null;
    const pick = candidates.find((v) => (nextLevel === null ? true : toNum(v.equipment_level) === nextLevel)) ?? candidates[0];
    if (pick) setVariantId(text(pick.item_id));
  };

  const selectLevel = (l: number) => {
    const currentRarity = chosen ? toNum(chosen.rarity) : null;
    const pick = variants.find(
      (v) => (currentRarity === null || toNum(v.rarity) === currentRarity) && toNum(v.equipment_level) === l,
    );
    if (pick) setVariantId(text(pick.item_id));
  };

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
    setRevealedEpiphany(null);
    setSelectedId(id);
    setVariantId(null);
  };

  const list = data?.entities ?? [];
  const total = data?.total ?? 0;
  useEffect(() => {
    if (revealedEpiphany && !list.some((e) => e.id === revealedEpiphany)) setRevealedEpiphany(null);
  }, [list, revealedEpiphany]);
  const counts = (data?.counts ?? {}) as Record<string, unknown>;
  const canonicalCount = toNum(data?.canonical_entity_count ?? counts.canonical_entities) ?? 0;
  const rawCount = toNum(data?.raw_record_count ?? counts.raw_catalog_records) ?? 0;
  const technicalUnresolved = (rawIndex?.unresolved ?? {}) as Record<string, unknown>;
  const technicalCorrections = Array.isArray(rawIndex?.corrections) ? (rawIndex?.corrections as unknown[]) : [];
  const technicalSetCorrections = Array.isArray(rawIndex?.set_artwork_corrections) ? (rawIndex?.set_artwork_corrections as unknown[]) : [];
  const selectedPieceIds = new Set((detail?.pieces ?? []).map(String));
  void selectedPieceIds;

  const pieceArtwork = useMemo(() => {
    const map: Record<string, string | null> = {};
    for (const pid of detail?.pieces ?? []) {
      const piece = setPieces[pid];
      if (!piece) continue;
      map[pid] = primaryArtwork(piece).url;
    }
    return map;
  }, [detail, setPieces]);

  const activeSetPiece = (pid: string, r: number, l: number): EntityVariant | null => {
    const p = setPieces[pid];
    return p ? chooseVariantForPiece(p, r, l) : null;
  };
  void activeSetPiece;

  const prepareFullSet = () => {
    if (!detail || !setResolve || setResolve.ok !== true) return;
    const atts = (setResolve.attachments ?? []).map((a) => ({
      item_id: a.item_id,
      count: 1,
      entity_id: a.piece_entity_id,
      rarity: a.rarity,
      equipment_level: a.equipment_level,
      variant_label: a.display_name,
      display_name: a.display_name,
      icon_url: a.icon_url,
    }));
    prepareInSparrow(atts, `Full set: ${entityName(detail)} (${atts.length} pieces, Rarity ${setRarity ?? '—'}${setLevel !== null ? `, Lv ${setLevel}` : ''})`);
  };

  const closeModal = () => {
    setRevealedEpiphany(null);
    setSelectedId(null);
    setDetail(null);
    setDetailError(null);
    setVariantId(null);
  };

  return (
    <div className="catalog-page gw-page catalog-page-restored">
      <PageHeader
        eyebrow="World"
        title="Game Catalog"
        description="Browse the authored catalog by artwork, inspect verified variants, equipment sets and effects, then prepare rewards for Sparrow Post."
        meta={
          <span className="canon-counts">
            {fmtNumber(canonicalCount, true)} canonical entities · {fmtNumber(rawCount, true)} raw records
          </span>
        }
        actions={
          <Segmented
            ariaLabel="Catalog view"
            value={mode}
            onChange={(v) => setMode(v)}
            options={[
              { value: 'canonical', label: 'Canonical catalog', icon: 'grid' },
              { value: 'technical', label: 'Technical & raw records', icon: 'terminal' },
            ]}
          />
        }
      />

      {mode === 'canonical' ? (
        <>
          <nav className="gw-cat-rail" aria-label="Catalog categories">
            {CATEGORIES.map((c) => {
              const count = categoryCounts[c.id];
              const active = category === c.id;
              return (
                <button
                  key={c.id || 'all'}
                  type="button"
                  className={cx('gw-cat-pill', active && 'is-active')}
                  aria-pressed={active}
                  onClick={() => {
                    setCategory(c.id);
                    if (c.id !== 'implements') setImplMode('pieces');
                  }}
                >
                  <Icon name={c.icon} size={14} />
                  <span className="gw-cat-pill-label">{c.label}</span>
                  <span className="gw-cat-pill-count">{count !== undefined ? fmtNumber(count, true) : '—'}</span>
                </button>
              );
            })}
          </nav>

          <div className="gw-cat-bar cat-canon-toolbar">
            <div className="search-input search-input-lg gw-cat-search">
              <Icon name="search" size={16} />
              <input
                className="input"
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search by name or raw item ID"
                aria-label="Search canonical catalog"
              />
              {query ? (
                <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label="Clear catalog search">
                  <Icon name="close" size={13} />
                </button>
              ) : null}
            </div>
            <div className="gw-cat-filters">
              <label className="filter-select gw-cat-select">
                <span className="sr-only">Rarity</span>
                <select className="select" value={rarityFilter} onChange={(e) => setRarityFilter(e.target.value)} aria-label="Filter by rarity">
                  <option value="">All rarities</option>
                  {[1, 2, 3, 4, 5].map((r) => (
                    <option key={r} value={r}>{rarityLabel(r)}</option>
                  ))}
                </select>
                <Icon name="chevronDown" size={14} className="select-caret" />
              </label>
              <label className="filter-select gw-cat-select">
                <span className="sr-only">Sort order</span>
                <select className="select" value={sort} onChange={(e) => setSort(e.target.value as 'name' | 'rarity' | 'id')} aria-label="Sort catalog">
                  <option value="name">Sort: Name (A–Z)</option>
                  <option value="rarity">Sort: Rarity</option>
                  <option value="id">Sort: Entity ID</option>
                </select>
                <Icon name="chevronDown" size={14} className="select-caret" />
              </label>
            </div>
          </div>

          {category === 'implements' ? (
            <div className="cat-impl-modes" role="group" aria-label="Implements browsing mode">
              <Segmented
                ariaLabel="Implements browsing mode"
                value={implMode}
                onChange={(v) => setImplMode(v)}
                options={[
                  { value: 'pieces', label: 'Pieces', icon: 'shield' },
                  { value: 'sets', label: 'Sets', icon: 'layers' },
                ]}
              />
              <span className="cat-impl-hint">
                {implMode === 'sets'
                  ? 'Browse the 16 verified equipment sets, inspect members and prepare a full set for Sparrow Post.'
                  : 'Browse individual equipment pieces; each piece links directly to its associated set.'}
              </span>
            </div>
          ) : null}

          <div className="gw-cat-resultbar">
            <span className="gw-cat-result-count">
              {loading ? 'Loading canonical catalog…' : `Showing ${list.length === 0 ? 0 : offset + 1}–${Math.min(offset + list.length, total)} of ${fmtNumber(total, true)} ${category === 'characters' ? 'characters' : category === 'epiphanies' ? 'epiphanies' : category === 'implements' ? (implMode === 'sets' ? 'equipment sets' : 'implement pieces') : 'canonical entities'}`}
              {debounced ? ` matching “${debounced}”` : ''}
            </span>
            {loading && list.length > 0 ? <span className="meta-stamp">updating…</span> : null}
          </div>

          {error ? (
            <div className="inline-alert warn" role="alert">
              Could not load the canonical catalog: {error.message}
            </div>
          ) : null}
          {!error && !loading && list.length === 0 ? (
            <div className="card gw-cat-empty">
              <Icon name="search" size={22} />
              <h3>No canonical entities matched</h3>
              <p>Try a different name, category, rarity or exact raw item ID.</p>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  setQuery('');
                  setCategory('');
                  setRarityFilter('');
                  setSort('name');
                  setImplMode('pieces');
                }}
              >
                Clear filters
              </button>
            </div>
          ) : null}

          {!error && loading && list.length === 0 ? (
            <div className="gw-cat-grid cat-canon-grid" aria-hidden="true">
              {Array.from({ length: 10 }, (_, i) => (
                <div className="gw-card gw-card-skeleton ce-card" key={i}>
                  <div className="gw-card-art" />
                  <div className="gw-card-info" />
                </div>
              ))}
            </div>
          ) : (
            <div className={cx('gw-cat-grid', 'cat-canon-grid', `cat-kind-${category || 'all'}`, category === 'implements' && implMode === 'sets' && 'cat-mode-sets')} aria-busy={loading}>
              {list.map((e) => (
                <EntityCard
                  key={e.id}
                  entity={e}
                  onOpen={openEntity}
                  epiphanyRevealed={revealedEpiphany === e.id}
                  onToggleEpiphany={
                    e.kind === 'epiphany'
                      ? (id) => {
                          setRevealedEpiphany((prev) => {
                            if (id === null) return prev === e.id ? null : prev;
                            return prev === id ? null : id;
                          });
                        }
                      : undefined
                  }
                  onOpenSet={openEntity}
                  pieceArtwork={pieceArtwork}
                />
              ))}
            </div>
          )}

          <div className="canon-pagination">
            <span className="canon-counts">
              {list.length === 0 ? 'No results' : `Page ${Math.floor(offset / PAGE_SIZE) + 1} of ${Math.max(1, Math.ceil(total / PAGE_SIZE))}`}
            </span>
            <div className="canon-actions">
              <button type="button" className="btn btn-ghost" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - PAGE_SIZE))}>
                <Icon name="chevronLeft" size={14} /> Previous
              </button>
              <button type="button" className="btn btn-ghost" disabled={offset + PAGE_SIZE >= total} onClick={() => setOffset(offset + PAGE_SIZE)}>
                Next <Icon name="chevronRight" size={14} />
              </button>
            </div>
          </div>
        </>
      ) : (
        <div className="canon-detail technical-records">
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
                      Open canonical entity · {entityName(rawResult.entity)}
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
                      <dt>Raw icon path</dt><dd className="mono">{rawResult.variant.icon_raw_path ?? '—'}</dd>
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
              <dt>Canonical entities</dt><dd>{fmtNumber(canonicalCount, true)}</dd>
              <dt>Raw records</dt><dd>{fmtNumber(rawCount, true)}</dd>
              <dt>Variants total</dt><dd>{fmtNumber(toNum(counts.variants_total) ?? 0, true)}</dd>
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
                    <tr><th>Entity</th><th>Raw variant</th><th>Before</th><th>After</th><th>Evidence</th></tr>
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

          {technicalSetCorrections.length > 0 ? (
            <div className="canon-section">
              <h4>Equipment set artwork corrections (showcase → verified member)</h4>
              <div className="canon-table-wrap">
                <table className="canon-raw-table">
                  <thead>
                    <tr><th>Set</th><th>Before showcase icon</th><th>Corrected member icon</th><th>Rule</th></tr>
                  </thead>
                  <tbody>
                    {technicalSetCorrections.map((c, i) => {
                      const rec = (c ?? {}) as Record<string, unknown>;
                      return (
                        <tr key={i}>
                          <td>{text(rec.set_name ?? rec.entity_id ?? '—')}</td>
                          <td className="mono">{text(rec.before_icon ?? '—')}</td>
                          <td className="mono">{text(rec.after_icon ?? '—')}</td>
                          <td>{text(rec.rule ?? 'member equipment artwork consensus')}</td>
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
                  <thead><tr><th>Raw ID</th><th>Reason / record</th></tr></thead>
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
        onClose={closeModal}
        title={detail ? entityName(detail) : 'Catalog entity'}
        eyebrow={detail ? `${entityCategoryLabel(detail)}${detail.kind === 'implement_piece' ? ` · ${entitySubtitle(detail)}` : ''}` : 'Canonical entity'}
        size="xl"
        bodyClassName="cat-detail-modal-body"
        footer={
          detail ? (
            <div className="canon-actions cat-detail-foot">
              <button type="button" className="btn btn-ghost" onClick={closeModal}>Close</button>
              {detail.kind === 'implement_set' ? (
                <button type="button" className="btn btn-primary" disabled={setResolving || setResolve?.ok !== true || setResolve.attachments?.length !== (detail.pieces ?? []).length} onClick={prepareFullSet}>
                  <Icon name="send" size={14} /> Prepare full set in Sparrow Post ({setResolve?.attachments?.length ?? 0}/{detail.pieces?.length ?? 0})
                </button>
              ) : detail.kind === 'character' ? (
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={!(detail.acquisition?.item_ids ?? []).length}
                  onClick={() => {
                    const itemId = detail.acquisition?.item_ids?.[0];
                    if (!itemId) return;
                    prepareInSparrow(
                      [{ item_id: itemId, count: 1, entity_id: detail.id, variant_label: entityName(detail), display_name: entityName(detail) }],
                      `Character acquisition item for ${entityName(detail)} (quantity locked to 1)`,
                    );
                  }}
                >
                  <Icon name="send" size={14} /> Prepare character in Sparrow Post
                </button>
              ) : chosen && chosen.grantable ? (
                <button type="button" className="btn btn-primary" onClick={() => prepareInSparrow([variantPrefill(detail, chosen)], `Selected variant ${variantName(detail, chosen)}`)}>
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
          <div className="canon-detail cat-entity-detail">
            <div className="canon-detail-head cat-detail-head">
              <div className="cat-detail-art">
                {detail.kind === 'implement_set' ? (
                  <SetArtworkComposition entity={detail} pieceArtwork={pieceArtwork} />
                ) : (
                  <EntityArt url={primaryArtwork(detail).url} name={entityName(detail)} rarity={chosen?.rarity ?? detail.rarity} portrait={detail.kind === 'character'} />
                )}
              </div>
              <div className="cat-detail-summary">
                <div className="canon-name" style={{ fontSize: 20 }}>{entityName(detail)}</div>
                <div className="canon-badges" style={{ marginTop: 8 }}>
                  <RarityTag rarity={detail.kind === 'implement_set' ? (setRarity ?? detail.rarity) : (chosen?.rarity ?? detail.rarity)} />
                  {detail.kind === 'implement_set' ? <span className="status-token is-info">{rarityRangeText(detail)} available</span> : null}
                  <span className="status-token is-info">{entityCategoryLabel(detail)}</span>
                  {detail.kind === 'implement_piece' ? <span className="status-token is-stopped">{entitySubtitle(detail) || 'Equipment'}</span> : null}
                  {detail.unresolved ? <span className="status-token is-warning">Fallback name</span> : null}
                  {detail.variants.some((v) => v.icon_resolution === 'sibling_consensus') ? (
                    <span className="status-token is-warning" title="Raw icon path retained in technical details">Artwork corrected from sibling consensus</span>
                  ) : null}
                </div>
                {detail.kind === 'character' ? (
                  <dl className="canon-kv cat-detail-kv">
                    <dt>Character ID</dt><dd className="mono">{detail.character_id}</dd>
                    <dt>Acquisition</dt><dd>{detail.acquisition?.mechanism?.replace(/_/g, ' ') ?? 'not configured'}</dd>
                    <dt>Acquisition item</dt><dd className="mono">{(detail.acquisition?.item_ids ?? []).join(', ') || '—'}</dd>
                    <dt>Duplicate ownership</dt><dd>{detail.acquisition?.duplicate_policy?.replace(/_/g, ' ') ?? 'not documented'}</dd>
                  </dl>
                ) : null}
                {detail.kind === 'epiphany' && chosenEffect?.unresolved ? (
                  <p className="cat-detail-summary-text">{chosenEffect.note}</p>
                ) : null}
              </div>
            </div>

            {detail.kind === 'implement_set' ? (
              <div className="set-explorer">
                <div className="set-explorer-head">
                  <div>
                    <h4>Equipment set</h4>
                    <p className="set-note">Selected rarity and level resolve all four verified member variants together.</p>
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
                            onClick={() => {
                              setSetRarity(r);
                              const first = setPieceList[0];
                              if (!first) return;
                              const levels = Array.from(new Set(grantableVariants(first).filter((v) => toNum(v.rarity) === r).map((v) => toNum(v.equipment_level)).filter((n): n is number => n !== null)))
                                .filter((l) => setPieceList.every((p) => grantableVariants(p).some((v) => toNum(v.rarity) === r && toNum(v.equipment_level) === l)))
                                .sort((a, b) => b - a);
                              setSetLevel(levels[0] ?? null);
                            }}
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
                          <button key={l} type="button" className="esel-level-chip" aria-pressed={setLevel === l} onClick={() => setSetLevel(l)}>
                            Lv {l}
                          </button>
                        ))}
                      </div>
                    </div>
                  </div>
                </div>

                {setPiecesLoading ? <p className="canon-muted">Loading verified equipment pieces…</p> : null}
                {setErrors.length > 0 ? (
                  <ul className="set-errors" role="alert">
                    {setErrors.map((err) => <li key={err}>{err}</li>)}
                  </ul>
                ) : null}
                {setResolve?.ok === true ? (
                  <div className="inline-alert ok" role="status">
                    <Icon name="check" size={14} /> All {resolvedPieceVariants.length} pieces resolve to an authored variant for Rarity {setRarity} · Lv {setLevel}.
                  </div>
                ) : null}

                <div className="set-members">
                  {(detail.pieces ?? []).map((pid) => {
                    const piece = setPieces[pid];
                    const v = piece && setRarity !== null && setLevel !== null ? chooseVariantForPiece(piece, setRarity, setLevel) : null;
                    const rows = v ? humanStats(v) : [];
                    return (
                      <article className="set-member card" key={pid}>
                        <div className="set-member-art">
                          <EntityArt url={piece ? primaryArtwork(piece).url : null} name={piece ? entityName(piece) : pid} rarity={v?.rarity ?? setRarity} />
                        </div>
                        <div className="set-member-body">
                          <span className="set-member-slot">{v?.slot_label || piece?.slot_label || 'Equipment'}</span>
                          <strong>{piece ? entityName(piece) : pid}</strong>
                          {v ? (
                            <>
                              <span className="set-member-meta">{rarityLabel(v.rarity)} · Lv {v.equipment_level ?? '—'} · item {text(v.item_id)}</span>
                              <ul className="set-member-stats">
                                {rows.map((r) => (
                                  <li key={r.key}><span>{r.label}</span><strong>{r.percent ? r.display : `+${r.display}`}</strong></li>
                                ))}
                              </ul>
                            </>
                          ) : (
                            <span className="set-member-meta">Variant unavailable for this selection</span>
                          )}
                          <button type="button" className="btn btn-sm btn-ghost set-member-open" onClick={() => openEntity(pid)}>
                            View piece details <Icon name="arrowRight" size={12} />
                          </button>
                        </div>
                      </article>
                    );
                  })}
                </div>

                <div className="set-totals-grid">
                  <section className="card set-total-card">
                    <h4>Combined base equipment stats</h4>
                    <p className="set-note">Sum of the 4 resolved piece variants at {rarityLabel(setRarity)} · Lv {setLevel ?? '—'}. Unrefined authored base values; secondary refinement is not modeled.</p>
                    {combinedStats.rows.length > 0 ? (
                      <ul className="set-stat-total">
                        {combinedStats.rows.map((r) => (
                          <li key={r.key}><span>{r.label}</span><strong>{r.percent ? r.display : `+${r.display}`}</strong></li>
                        ))}
                      </ul>
                    ) : (
                      <p className="canon-muted">No structured base stats are authored for this selection.</p>
                    )}
                  </section>
                  <section className="card set-total-card">
                    <h4>Set effect &amp; conditions</h4>
                    {activeSetEffect?.text ? (
                      <p className="set-effect-text">{activeSetEffect.text}</p>
                    ) : (
                      <p className="set-effect-text set-unresolved">{activeSetEffect?.note || 'No verified authored set bonus is available for this set.'}</p>
                    )}
                    {activeSetEffect?.text && activeSetEffect.note ? <p className="set-note">{activeSetEffect.note}</p> : null}
                    {activeSetEffect && activeSetEffect.conflicts.length > 0 ? (
                      <div className="set-conflict-note" role="note">
                        <strong>Authored record conflict.</strong> The equipped member variants agree on this 4-piece bonus, but {activeSetEffect.conflicts.length} authored set record{activeSetEffect.conflicts.length === 1 ? '' : 's'} ({activeSetEffect.conflicts.map((c) => c.item_id).join(', ')}) resolve to different values. The member equipment consensus is shown here; the conflicting records remain visible in Technical details and are not silently rewritten.
                      </div>
                    ) : null}
                    <p className="set-note">Conditional 4-piece set bonus applies when all four pieces are equipped. It is shown separately from combined base equipment statistics and from individual piece stats.</p>
                  </section>
                </div>

                {setResolving ? <p className="canon-muted">Checking selection with backend…</p> : null}
                <p className="canon-muted set-foot-note">
                  Every piece resolves individually to an authored variant before dispatch; incompatible rarity/level combinations are refused instead of substituting pieces.
                </p>
              </div>
            ) : (
              <>
                {variants.length > 0 ? (
                  <div className="cat-variant-panel">
                    <div className="esel-field">
                      <span className="esel-field-label">Rarity</span>
                      <div className="esel-chip-row" role="group" aria-label="Available rarity">
                        {entityRarityOptions.map((r) => (
                          <button key={r} type="button" className={cx('esel-rarity-chip', `rarity-${rarityTone(r)}`)} aria-pressed={chosen ? toNum(chosen.rarity) === r : false} onClick={() => selectRarity(r)}>
                            <span className="rarity-diamond" aria-hidden="true" /> R{r}
                          </button>
                        ))}
                      </div>
                    </div>
                    {entityLevelOptions.length > 0 ? (
                      <div className="esel-field">
                        <span className="esel-field-label">Drop / equipment level</span>
                        <div className="esel-chip-row" role="group" aria-label="Available level">
                          {entityLevelOptions.map((l) => (
                            <button key={l} type="button" className="esel-level-chip" aria-pressed={chosen ? toNum(chosen.equipment_level) === l : false} onClick={() => selectLevel(l)}>
                              Lv {l}
                            </button>
                          ))}
                        </div>
                      </div>
                    ) : null}
                  </div>
                ) : (
                  <div className="canon-section">
                    <p className="canon-muted" style={{ margin: 0 }}>This entity has no grantable variant; it is retained for inspection and cannot be sent as a reward.</p>
                  </div>
                )}

                {chosen ? (
                  <div className="cat-selected-variant">
                    <div className="cat-selected-head">
                      <div className="cat-selected-art">
                        <EntityArt url={chosen.icon_url ?? detail.icon_url} name={variantName(detail, chosen)} rarity={chosen.rarity} portrait={detail.kind === 'character'} />
                      </div>
                      <div className="cat-selected-info">
                        <span className="esel-kicker">Selected variant</span>
                        <h4>{variantName(detail, chosen)}</h4>
                        <div className="esel-selected-badges">
                          <span className={cx('esel-mini-badge', `rarity-${rarityTone(chosen.rarity)}`)}><span className="rarity-diamond" aria-hidden="true" /> {rarityLabel(chosen.rarity)}</span>
                          {chosen.equipment_level !== null && chosen.equipment_level !== undefined ? <span className="esel-mini-badge">Lv {chosen.equipment_level}</span> : null}
                          {chosen.slot_label ? <span className="esel-mini-badge">{chosen.slot_label}</span> : null}
                        </div>
                        <span className="esel-raw-id">Technical item ID {text(chosen.item_id)}{chosen.reward_class ? ` · ${chosen.reward_class.replace(/_/g, ' ')}` : ''}</span>
                      </div>
                    </div>
                    {humanStats(chosen).length > 0 ? (
                      <div className="cat-stats-grid">
                        <section className="card cat-stat-card">
                          <h4>Main statistics</h4>
                          <ul className="esel-stat-list">
                            {humanStats(chosen).filter((s) => s.group === 'main').map((s) => (
                              <li key={s.key}><span>{s.label}</span><strong>{s.percent ? s.display : `+${s.display}`}</strong></li>
                            ))}
                          </ul>
                        </section>
                        <section className="card cat-stat-card">
                          <h4>Secondary statistics</h4>
                          <ul className="esel-stat-list">
                            {humanStats(chosen).filter((s) => s.group === 'sub').map((s) => (
                              <li key={s.key}><span>{s.label}</span><strong>{s.percent ? s.display : `+${s.display}`}</strong></li>
                            ))}
                          </ul>
                        </section>
                      </div>
                    ) : null}
                    <div className="canon-section cat-effect-section">
                      <h4>{chosenEffect?.label || (detail.kind === 'epiphany' ? 'Epiphany effect' : 'Effect')}</h4>
                      {chosenEffect?.text ? (
                        <>
                          <p className="canon-desc">{chosenEffect.text}</p>
                          {chosenEffect.note ? <p className="canon-muted">{chosenEffect.note}</p> : null}
                        </>
                      ) : chosenEffect?.unresolved ? (
                        <p className="canon-desc set-unresolved">{chosenEffect.note}</p>
                      ) : (
                        <p className="canon-muted">No authored description is available for this variant.</p>
                      )}
                    </div>
                    {(chosen.warnings ?? []).length > 0 ? (
                      <ul className="esel-warnings">
                        {(chosen.warnings ?? []).map((w) => <li key={w}>{w}</li>)}
                      </ul>
                    ) : null}
                  </div>
                ) : null}
              </>
            )}

            <details className="cat-technical">
              <summary>Technical details</summary>
              <dl className="canon-kv">
                <dt>Canonical entity ID</dt><dd className="mono">{detail.id}</dd>
                <dt>Kind</dt><dd>{detail.kind ?? '—'}</dd>
                <dt>Raw record IDs</dt><dd className="mono">{(detail.raw_record_ids ?? []).join(', ') || '—'}</dd>
                <dt>Selected raw item ID</dt><dd className="mono">{chosen ? text(chosen.item_id) : '—'}</dd>
                <dt>Variant ID</dt><dd className="mono">{chosen?.variant_id ?? '—'}</dd>
                <dt>Description status</dt><dd className="mono">{chosen?.description_status ?? '—'}</dd>
                <dt>Description params</dt><dd className="mono">{(chosen?.description_params ?? []).join(', ') || '—'}</dd>
                <dt>Description params source</dt><dd className="mono">{chosen?.description_params_source ?? '—'}</dd>
                <dt>Raw description template</dt><dd className="mono">{chosen?.description ?? '—'}</dd>
                <dt>Icon raw path</dt><dd className="mono">{chosen?.icon_raw_path ?? chosen?.icon ?? '—'}</dd>
                <dt>Icon used</dt><dd className="mono">{chosen?.icon ?? '—'}</dd>
                <dt>Provenance</dt><dd className="mono">{detail.provenance ? JSON.stringify(detail.provenance) : '—'}</dd>
              </dl>
              <pre className="canon-desc" style={{ fontSize: 11, marginTop: 6 }}>{JSON.stringify({ technical: detail.technical, set_effect: detail.set_effect, member_artwork: memberArtwork(detail), variant_raw: chosen?.raw, description_resolution: chosen?.description_resolution, description_issues: chosen?.description_issues, description_fallback_rejected: chosen?.description_fallback_rejected }, null, 2)}</pre>
            </details>
          </div>
        ) : null}
      </Modal>
    </div>
  );
}

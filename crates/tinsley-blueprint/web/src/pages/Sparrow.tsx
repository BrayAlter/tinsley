import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { FormEvent, ReactNode } from 'react';
import { ApiError, api, toApiError } from '../api';
import { useAccounts, useAsync, useDebounced } from '../hooks';
import { normalizeCatalogMeta, normalizeCatalogPage, normalizeDeliveries, normalizeMailPreview, normalizeMailSend } from '../normalize';
import { coerceItemId } from '../dev';
import { fallbackItemLabel, itemKey, rememberItems, useItemNames } from '../names';
import type { CatalogItem, CatalogMeta, CatalogPage, Id, MailAttachment, MailDelivery, MailPayload, MailPreview } from '../types';
import { navigate } from '../router';
import type { Route } from '../router';
import { isStaffRole, useCapability, useSession } from '../session';
import { clampInt, cx, fmtDateTime, fmtNumber, fmtRelative, localInputToMs, msToLocalInput, text, titleCase } from '../format';
import { Icon } from '../components/Icons';
import { AccountPicker } from '../components/AccountPicker';
import { ItemIcon, ItemPicker, RarityPill, rarityLabel, rarityTone } from '../components/CatalogBits';
import { EntitySelector } from '../components/EntitySelector';
import type { EntitySelection } from '../components/EntitySelector';
import { NumberField } from '../components/NumberField';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { Modal } from '../components/Modal';
import { BrandEmblem } from '../components/Brand';
import { useToast } from '../components/Toast';
import {
  AccessNotice,
  CapabilityNotice,
  Card,
  EmptyState,
  ErrorState,
  Field,
  InlineAlert,
  PageHeader,
  Pill,
  Segmented,
  Skeleton,
  SkeletonRows,
} from '../components/ui';

type RecipientMode = 'single' | 'multiple' | 'all';
type PickSort = 'name' | 'id' | 'rarity';

/** Catalog page size inside the attachment browser drawer. */
const PICK_PAGE = 24;

/* ------------------------------------------------------------------ */
/* Catalog icon lookup (icon_url is not part of the shared name cache) */
/* ------------------------------------------------------------------ */

const iconCache = new Map<string, string | null>();

function useCatalogIcons(ids: Id[]): Record<string, string | null> {
  const keys = useMemo(() => Array.from(new Set(ids.map(text).filter(Boolean))), [ids]);
  const signature = keys.join('|');
  const [icons, setIcons] = useState<Record<string, string | null>>(() => {
    const out: Record<string, string | null> = {};
    for (const key of keys) {
      if (iconCache.has(key)) out[key] = iconCache.get(key) ?? null;
    }
    return out;
  });

  useEffect(() => {
    let cancelled = false;
    const list = signature ? signature.split('|') : [];
    if (list.length === 0) return;
    const snapshot = (): Record<string, string | null> => {
      const next: Record<string, string | null> = {};
      for (const key of list) {
        if (iconCache.has(key)) next[key] = iconCache.get(key) ?? null;
      }
      return next;
    };
    setIcons(snapshot());
    const missing = list.filter((key) => !iconCache.has(key));
    if (missing.length === 0) return;
    void (async () => {
      for (const key of missing) {
        if (cancelled) return;
        try {
          const raw = await api<unknown>(`/api/catalog/${encodeURIComponent(key)}`);
          const obj = raw && typeof raw === 'object' ? (raw as { icon_url?: unknown }) : null;
          const url = obj && typeof obj.icon_url === 'string' ? obj.icon_url : null;
          iconCache.set(key, url);
        } catch {
          iconCache.set(key, null);
        }
      }
      if (cancelled) return;
      setIcons(snapshot());
    })();
    return () => {
      cancelled = true;
    };
  }, [signature]);

  return icons;
}

interface MailTileItem {
  item_id: Id;
  name: string;
  category: string | null;
  rarity: number | null;
  count: number;
  icon_url: string | null;
}

function MailItemTiles({ items, label }: { items: MailTileItem[]; label: string }) {
  return (
    <ul className="sp-enclosed-list" aria-label={label}>
      {items.map((item) => (
        <li className="sp-enclosed-item" key={text(item.item_id)}>
          <ItemIcon
            item={{ id: item.item_id, name: item.name, category: item.category, rarity: item.rarity, icon_url: item.icon_url }}
            size="sm"
          />
          <span className="sp-enclosed-text">
            <span className="sp-enclosed-name" title={item.name}>{item.name}</span>
            {item.category ? <span className="sp-enclosed-cat">{item.category.replace(/_/g, ' ')}</span> : null}
          </span>
          <span className="sp-enclosed-qty mono" title={`Quantity ${fmtNumber(item.count, true)}`}>
            ×{fmtNumber(item.count, true)}
          </span>
        </li>
      ))}
    </ul>
  );
}

/* ------------------------------------------------------------------ */
/* Attachment browser (real catalog items + API icons, multi-select)   */
/* ------------------------------------------------------------------ */

function AttachmentBrowser({
  attachedKeys,
  onClose,
  onAdd,
}: {
  attachedKeys: Set<string>;
  onClose: () => void;
  onAdd: (items: CatalogItem[]) => void;
}) {
  const [query, setQuery] = useState('');
  const debounced = useDebounced(query.trim(), 280);
  const [category, setCategory] = useState('');
  const [rarity, setRarity] = useState('');
  const [sort, setSort] = useState<PickSort>('name');
  const [offset, setOffset] = useState(0);
  const [tick, setTick] = useState(0);
  const [items, setItems] = useState<CatalogItem[]>([]);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<ApiError | null>(null);
  const [staged, setStaged] = useState<Record<string, CatalogItem>>({});
  const seq = useRef(0);

  const metaState = useAsync<CatalogMeta>(
    (signal) => api<CatalogMeta>('/api/catalog/meta', { signal }).then(normalizeCatalogMeta),
    [],
  );

  // A filter change always restarts from the first page.
  useEffect(() => {
    setOffset(0);
  }, [debounced, category, rarity, sort]);

  useEffect(() => {
    let cancelled = false;
    const my = ++seq.current;
    setLoading(true);
    setError(null);
    const params = new URLSearchParams();
    params.set('limit', String(PICK_PAGE));
    params.set('offset', String(offset));
    if (debounced) params.set('q', debounced);
    if (category) params.set('category', category);
    if (rarity !== '') params.set('rarity', rarity);
    params.set('sort', sort);
    api<CatalogPage>(`/api/catalog?${params.toString()}`)
      .then((raw) => {
        if (cancelled || my !== seq.current) return;
        const page = normalizeCatalogPage(raw);
        rememberItems(page.items);
        setItems(page.items);
        setTotal(page.total);
        setLoading(false);
      })
      .catch((err: unknown) => {
        if (cancelled || my !== seq.current) return;
        setError(toApiError(err));
        setItems([]);
        setTotal(0);
        setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [debounced, category, rarity, sort, offset, tick]);

  const categoryOptions = useMemo(() => {
    const fromMeta = metaState.data?.categories ?? [];
    if (fromMeta.length > 0) return fromMeta.map((c) => ({ id: c.id, label: c.label || titleCase(c.id), count: c.count }));
    const seen = new Map<string, number>();
    for (const it of items) seen.set(it.category, (seen.get(it.category) ?? 0) + 1);
    return Array.from(seen.entries()).map(([id, count]) => ({ id, label: titleCase(id), count }));
  }, [metaState.data, items]);

  const rarityOptions = useMemo(() => {
    const fromMeta = metaState.data?.rarities ?? [];
    if (fromMeta.length > 0) return [...fromMeta].sort((a, b) => a - b);
    const seen = new Set<number>();
    for (const it of items) if (it.rarity !== null) seen.add(it.rarity);
    return Array.from(seen).sort((a, b) => a - b);
  }, [metaState.data, items]);

  const filtersActive = Boolean(debounced || category || rarity !== '' || sort !== 'name');
  const clearFilters = () => {
    setQuery('');
    setCategory('');
    setRarity('');
    setSort('name');
  };

  const stagedList = useMemo(() => Object.values(staged), [staged]);

  const toggle = (item: CatalogItem) => {
    const key = text(item.id);
    if (attachedKeys.has(key)) return;
    setStaged((prev) => {
      const next = { ...prev };
      if (next[key]) delete next[key];
      else next[key] = item;
      return next;
    });
  };

  const pages = Math.max(1, Math.ceil(total / PICK_PAGE));
  const page = Math.floor(offset / PICK_PAGE) + 1;
  const from = total === 0 ? 0 : Math.min(offset + 1, total);
  const to = Math.min(offset + PICK_PAGE, total);

  return (
    <Modal
      open
      onClose={onClose}
      eyebrow="Sparrow Post · Catalog browser"
      title="Attach catalog items"
      size="xl"
      variant="drawer"
      footer={
        <>
          <span className="drawer-foot-note">
            {stagedList.length > 0
              ? `${fmtNumber(stagedList.length, true)} item${stagedList.length === 1 ? '' : 's'} selected. Each is attached with quantity 1 — adjust quantities in the composer.`
              : 'Select catalog items to enclose. Icons are the catalog assets returned by the server.'}
          </span>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="button" className="btn btn-primary" onClick={() => onAdd(stagedList)} disabled={stagedList.length === 0}>
            <Icon name="plus" size={15} />
            {stagedList.length > 0 ? `Add ${fmtNumber(stagedList.length, true)} item${stagedList.length === 1 ? '' : 's'}` : 'Add selected'}
          </button>
        </>
      }
    >
      <div className="sp-browse">
        <div className="sp-browse-toolbar">
          <div className="search-input sp-browse-search">
            <Icon name="search" size={15} />
            <input
              className="input"
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search the catalog by name or ID…"
              aria-label="Search catalog items"
              autoComplete="off"
              spellCheck={false}
              data-autofocus
            />
            {query ? (
              <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label="Clear item search">
                <Icon name="close" size={13} />
              </button>
            ) : null}
          </div>
          <div className="sp-browse-filters">
            <select className="select select-sm" value={category} onChange={(e) => setCategory(e.target.value)} aria-label="Filter by category">
              <option value="">All categories</option>
              {categoryOptions.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.label}
                </option>
              ))}
              {category && !categoryOptions.some((c) => c.id === category) ? <option value={category}>{titleCase(category)}</option> : null}
            </select>
            <select className="select select-sm" value={rarity} onChange={(e) => setRarity(e.target.value)} aria-label="Filter by rarity">
              <option value="">All rarities</option>
              {rarityOptions.map((r) => (
                <option key={r} value={String(r)}>
                  {rarityLabel(r)}
                </option>
              ))}
              {rarity !== '' && !rarityOptions.some((r) => String(r) === rarity) ? (
                <option value={rarity}>{rarityLabel(Number(rarity))}</option>
              ) : null}
            </select>
            <select className="select select-sm" value={sort} onChange={(e) => setSort(e.target.value as PickSort)} aria-label="Sort catalog items">
              <option value="name">Sort: Name</option>
              <option value="id">Sort: Item ID</option>
              <option value="rarity">Sort: Rarity</option>
            </select>
            {filtersActive ? (
              <button type="button" className="btn btn-sm btn-ghost" onClick={clearFilters}>
                <Icon name="close" size={13} />
                Clear
              </button>
            ) : null}
          </div>
        </div>

        <div className="sp-browse-status" aria-live="polite">
          {loading && items.length === 0 ? (
            <span className="sp-browse-status-text">Loading catalog items…</span>
          ) : error ? (
            <span className="sp-browse-status-text is-error">Catalog request failed.</span>
          ) : (
            <>
              <span className="sp-browse-status-text">
                {items.length === 0 ? (
                  'No items'
                ) : (
                  <>
                    Showing <span className="mono">{fmtNumber(from, true)}–{fmtNumber(to, true)}</span> of{' '}
                    <span className="mono">{fmtNumber(total, true)}</span> item{total === 1 ? '' : 's'}
                    {filtersActive ? ' matching these filters' : ''}
                  </>
                )}
              </span>
              {loading && items.length > 0 ? (
                <span className="meta-stamp">
                  <span className="spinner spinner-inline" aria-hidden="true" /> updating…
                </span>
              ) : null}
              {stagedList.length > 0 ? <span className="sp-browse-staged mono">{fmtNumber(stagedList.length, true)} selected</span> : null}
            </>
          )}
        </div>

        {error ? (
          <ErrorState compact error={error} title="Could not load the catalog" onRetry={() => setTick((t) => t + 1)} />
        ) : loading && items.length === 0 ? (
          <div className="sp-pick-grid sp-pick-grid-skel" aria-hidden="true">
            {Array.from({ length: 8 }, (_, i) => (
              <div className="sp-pick-skel" key={i}>
                <Skeleton className="sp-pick-skel-art" />
                <Skeleton className="sp-pick-skel-line" />
                <Skeleton className="sp-pick-skel-line is-short" />
              </div>
            ))}
          </div>
        ) : items.length === 0 ? (
          <EmptyState
            compact
            icon="package"
            title="No catalog items match these filters"
            hint={filtersActive ? 'Try a different search term, category or rarity.' : 'The catalog endpoint returned no items.'}
            action={
              filtersActive ? (
                <button type="button" className="btn btn-sm" onClick={clearFilters}>
                  Clear filters
                </button>
              ) : undefined
            }
          />
        ) : (
          <ul className="sp-pick-grid" aria-label="Catalog items">
            {items.map((item) => {
              const key = text(item.id);
              const attached = attachedKeys.has(key);
              const isStaged = !attached && Boolean(staged[key]);
              const label = item.name || fallbackItemLabel(item.id);
              return (
                <li key={key}>
                  <button
                    type="button"
                    className={cx('sp-pick-card', `rarity-${rarityTone(item.rarity)}`, isStaged && 'is-staged', attached && 'is-attached')}
                    onClick={() => toggle(item)}
                    disabled={attached}
                    aria-pressed={attached || isStaged}
                    aria-label={`${label}${attached ? ' — already enclosed' : isStaged ? ' — selected' : ''}`}
                    title={attached ? 'Already enclosed on this dispatch' : isStaged ? `Remove ${label} from the selection` : `Select ${label}`}
                  >
                    <span className="sp-pick-art">
                      <ItemIcon item={item} size="lg" />
                      <span className="sp-pick-mark" aria-hidden="true">
                        {attached || isStaged ? <Icon name="check" size={12} strokeWidth={2.4} /> : null}
                      </span>
                    </span>
                    <span className="sp-pick-body">
                      <span className="sp-pick-name">{label}</span>
                      <span className="sp-pick-meta">
                        <span className="mono">#{key}</span>
                        <span className="sp-pick-cat">{item.category ? titleCase(item.category) : 'Uncategorized'}</span>
                      </span>
                      <span className="sp-pick-foot">
                        <RarityPill rarity={item.rarity} />
                        {attached ? <span className="sp-pick-tag">Enclosed</span> : isStaged ? <span className="sp-pick-tag is-selected">Selected</span> : null}
                      </span>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}

        {!error && pages > 1 ? (
          <div className="sp-browse-pager">
            <span className="sp-pager-info mono">
              Page {page} of {pages}
            </span>
            <div className="sp-pager-btns">
              <button type="button" className="btn btn-sm" onClick={() => setOffset(Math.max(0, offset - PICK_PAGE))} disabled={loading || offset <= 0}>
                <Icon name="chevronLeft" size={14} />
                Previous
              </button>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => setOffset(offset + PICK_PAGE)}
                disabled={loading || offset + PICK_PAGE >= total}
              >
                Next
                <Icon name="chevronRight" size={14} />
              </button>
            </div>
          </div>
        ) : null}
      </div>
    </Modal>
  );
}

/* ------------------------------------------------------------------ */
/* Page                                                                */
/* ------------------------------------------------------------------ */

export function SparrowPage({ route }: { route: Route }) {
  const { user } = useSession();
  const staff = isStaffRole(user.role);
  const { feature: mailFeature, blocked: capabilityBlocked } = useCapability('sparrow_post_mail');
  const toast = useToast();
  const accountsState = useAccounts();
  const accounts = accountsState.accounts;

  /* ----------------------------- composer ---------------------------- */
  const [mode, setMode] = useState<RecipientMode>('multiple');
  const [recipients, setRecipients] = useState<string[]>([]);
  const [subject, setSubject] = useState('');
  const [body, setBody] = useState('');
  const [attachments, setAttachments] = useState<MailAttachment[]>([]);
  const [expiresEnabled, setExpiresEnabled] = useState(false);
  const [expiresLocal, setExpiresLocal] = useState('');
  const [sendError, setSendError] = useState<string | null>(null);
  const prefillRef = useRef('');
  const [prefillNote, setPrefillNote] = useState<string | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [selectorOpen, setSelectorOpen] = useState(false);

  /* ---------------- canonical prefill from Catalog/Welcome ---------------- */
  useEffect(() => {
    try {
      const raw = window.sessionStorage.getItem('bp.sparrow.prefill');
      if (!raw) return;
      window.sessionStorage.removeItem('bp.sparrow.prefill');
      const parsed = JSON.parse(raw) as { attachments?: MailAttachment[]; note?: string };
      if (Array.isArray(parsed.attachments) && parsed.attachments.length > 0) {
        setAttachments((prev) => {
          const next = [...prev];
          for (const entry of parsed.attachments ?? []) {
            if (!entry || entry.item_id === undefined) continue;
            const existing = next.findIndex((a) => text(a.item_id) === text(entry.item_id));
            if (existing >= 0) next[existing] = { ...next[existing], ...entry };
            else next.push({ ...entry, count: Math.max(1, Math.floor(Number(entry.count) || 1)) });
          }
          return next;
        });
        const note = parsed.note || 'Canonical selection prefilled.';
        setPrefillNote(`Prefilled: ${note}. Review the server preview before dispatch.`);
        toast.push(note, 'info', 'Canonical selection prefilled');
      }
    } catch {
      /* ignore malformed prefill */
    }
  }, [toast]);

  const onSelectCanonical = (sel: EntitySelection) => {
    setAttachments((prev) => {
      const next = [...prev];
      const entry: MailAttachment = {
        item_id: sel.item_id,
        count: sel.special_acquisition ? 1 : sel.count,
        entity_id: sel.entity_id,
        rarity: sel.rarity ?? null,
        equipment_level: sel.equipment_level ?? null,
        variant_label: sel.variant_label,
        display_name: sel.display_name,
        icon_url: sel.icon_url ?? null,
      };
      const i = next.findIndex((a) => text(a.item_id) === text(sel.item_id));
      if (i >= 0) next[i] = { ...next[i], ...entry };
      else next.push(entry);
      return next;
    });
    setSelectorOpen(false);
    toast.push(
      `${sel.display_name} (${sel.special_acquisition ? 'character acquisition' : `raw ${sel.item_id}`}) attached.`,
      'ok',
      'Canonical attachment added',
    );
  };

  /* ----------------------------- prefill ----------------------------- */
  useEffect(() => {
    const itemsParam = route.query.items ?? '';
    const toParam = route.query.to ?? '';
    const sig = `${itemsParam}|${toParam}`;
    if (!sig.replace('|', '').trim() || prefillRef.current === sig) return;
    prefillRef.current = sig;
    const notes: string[] = [];

    if (itemsParam) {
      const parsed: MailAttachment[] = [];
      for (const part of itemsParam.split(',')) {
        const chunk = part.trim();
        if (!chunk) continue;
        const idx = chunk.lastIndexOf(':');
        const idPart = (idx >= 0 ? chunk.slice(0, idx) : chunk).trim();
        const countRaw = idx >= 0 ? chunk.slice(idx + 1) : '1';
        if (!idPart) continue;
        const parsedCount = Number(countRaw);
        const count = Number.isFinite(parsedCount) ? clampInt(parsedCount, 1, 9999) : 1;
        parsed.push({ item_id: coerceItemId(idPart), count });
      }
      if (parsed.length > 0) {
        setAttachments((prev) => {
          const next = [...prev];
          for (const entry of parsed) {
            const existing = next.findIndex((a) => text(a.item_id) === text(entry.item_id));
            if (existing >= 0) next[existing] = { ...next[existing], count: entry.count };
            else next.push(entry);
          }
          return next;
        });
        notes.push(`${parsed.length} catalog item${parsed.length === 1 ? '' : 's'} attached`);
      }
    }
    if (toParam) {
      setMode('single');
      setRecipients([toParam]);
      notes.push(`recipient ${toParam} prefilled`);
    }
    if (notes.length > 0) {
      setPrefillNote(`Prefilled from link: ${notes.join(' · ')}.`);
      toast.push(notes.join(' · '), 'info', 'Composer prefilled');
    }
    navigate('sparrow', { replace: true });
  }, [route.query.items, route.query.to, toast]);

  /* --------------------------- attachments --------------------------- */
  const addAttachment = (item: CatalogItem) => {
    rememberItems([item]);
    setAttachments((prev) => {
      const key = text(item.id);
      if (prev.some((a) => text(a.item_id) === key)) return prev;
      return [...prev, { item_id: coerceItemId(item.id), count: 1 }];
    });
  };
  const setAttachmentCount = (key: string, count: number) => {
    setAttachments((prev) => prev.map((a) => (text(a.item_id) === key ? { ...a, count } : a)));
  };
  const removeAttachment = (key: string) => {
    setAttachments((prev) => prev.filter((a) => text(a.item_id) !== key));
  };
  const openPicker = () => setPickerOpen(true);
  const addSelectedItems = (items: CatalogItem[]) => {
    for (const item of items) addAttachment(item);
    setPickerOpen(false);
  };

  /* ----------------------------- payload ----------------------------- */
  const expiresMs = expiresEnabled ? localInputToMs(expiresLocal) : null;
  const expiryInvalid = expiresEnabled && (expiresMs === null || expiresMs <= Date.now());

  const buildPayload = useCallback((): MailPayload => {
    const list: 'all' | string[] = mode === 'all' ? 'all' : mode === 'single' ? recipients.slice(0, 1) : recipients;
    return {
      recipients: list,
      subject: subject.trim(),
      body,
      attachments,
      expires_at_ms: expiresEnabled ? expiresMs : null,
    };
  }, [mode, recipients, subject, body, attachments, expiresEnabled, expiresMs]);

  const payloadKey = JSON.stringify(buildPayload());
  const debouncedKey = useDebounced(payloadKey, 550);

  const issues: string[] = [];
  if (mode !== 'all' && recipients.length === 0) issues.push('Choose at least one recipient.');
  if (!subject.trim()) issues.push('Write a subject.');
  else if (subject.trim().length > 200) issues.push('Subject must be at most 200 characters.');
  if (body.length > 5000) issues.push('Message body must be at most 5,000 characters.');
  if (!attachments.every((a) => Number.isInteger(a.count) && a.count >= 1 && a.count <= 9999)) {
    issues.push('Every attachment needs a whole-number quantity between 1 and 9,999 and must exist in the catalog.');
  }
  if (expiresEnabled && expiresMs === null) issues.push('Pick an expiry date and time, or turn the expiry off.');
  else if (expiryInvalid) issues.push('Expiry must be in the future.');

  const basicReady = (mode === 'all' || recipients.length > 0) && subject.trim().length > 0 && subject.trim().length <= 200;

  /* ----------------------------- preview ----------------------------- */
  const [preview, setPreview] = useState<MailPreview | null>(null);
  const [previewError, setPreviewError] = useState<ApiError | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewStamp, setPreviewStamp] = useState<number | null>(null);
  const previewSeq = useRef(0);

  const runPreview = useCallback(async (payload: MailPayload): Promise<{ data: MailPreview | null; error: ApiError | null }> => {
    const seq = ++previewSeq.current;
    setPreviewLoading(true);
    setPreviewError(null);
    try {
      const raw = await api<unknown>('/api/mail/preview', { method: 'POST', body: payload });
      if (seq !== previewSeq.current) return { data: null, error: null };
      const parsed = normalizeMailPreview(raw);
      setPreview(parsed);
      setPreviewStamp(Date.now());
      setPreviewLoading(false);
      return { data: parsed, error: null };
    } catch (err) {
      if (seq !== previewSeq.current) return { data: null, error: null };
      const e = toApiError(err);
      setPreviewError(e);
      setPreview(null);
      setPreviewLoading(false);
      return { data: null, error: e };
    }
  }, []);

  // Live preview: automatically validate against /api/mail/preview once inputs are complete.
  // Body may be empty (backend allows 0..=5000 characters); subject is required (<=200).
  useEffect(() => {
    if (!staff || capabilityBlocked) return;
    let p: MailPayload;
    try {
      p = JSON.parse(debouncedKey) as MailPayload;
    } catch {
      return;
    }
    const hasRecipients = p.recipients === 'all' || p.recipients.length > 0;
    const complete =
      hasRecipients &&
      p.subject.trim().length > 0 &&
      p.subject.trim().length <= 200 &&
      p.body.length <= 5000 &&
      p.attachments.every((a) => Number.isInteger(a.count) && a.count >= 1 && a.count <= 9999) &&
      (p.expires_at_ms === null || p.expires_at_ms > Date.now());
    if (!complete) return;
    void runPreview(p);
  }, [debouncedKey, staff, capabilityBlocked, runPreview]);

  const previewFresh = preview !== null && previewStamp !== null && payloadKey === debouncedKey && !previewLoading;

  /* ------------------------------ sending ---------------------------- */
  const [sendState, setSendState] = useState<{ payload: MailPayload; preview: MailPreview } | null>(null);
  const [sending, setSending] = useState(false);
  const [sendDialogError, setSendDialogError] = useState<string | null>(null);
  const [reason, setReason] = useState('');

  const history = useAsync<MailDelivery[]>(
    (signal) =>
      !staff || capabilityBlocked
        ? Promise.resolve([])
        : api<unknown>('/api/mail', { signal })
            .then(normalizeDeliveries)
            .then((list) => [...list].sort((a, b) => (b.created_at_ms ?? 0) - (a.created_at_ms ?? 0))),
    [staff, capabilityBlocked],
  );
  const deliveries = history.data ?? [];
  const [expanded, setExpanded] = useState<Set<string>>(new Set());

  /* ----- names + icons for composer attachments and opened history ----- */
  const historyAttachmentIds = useMemo(() => {
    const ids: Id[] = [];
    deliveries.forEach((d, i) => {
      if (!expanded.has(`${d.batch_id}-${i}`)) return;
      for (const a of d.attachments) ids.push(a.item_id);
    });
    return ids;
  }, [deliveries, expanded]);
  const attachmentIds = useMemo(
    () => [...attachments.map((a) => a.item_id), ...historyAttachmentIds],
    [attachments, historyAttachmentIds],
  );
  const nameMap = useItemNames(attachmentIds);
  const iconMap = useCatalogIcons(attachmentIds);
  const attachedKeys = useMemo(() => new Set(attachments.map((a) => text(a.item_id))), [attachments]);

  const resetComposer = () => {
    setRecipients([]);
    setSubject('');
    setBody('');
    setAttachments([]);
    setExpiresEnabled(false);
    setExpiresLocal('');
    setSendError(null);
    setPrefillNote(null);
    setPreview(null);
    setPreviewStamp(null);
    setPreviewError(null);
  };

  const handlePreviewClick = async () => {
    setSendError(null);
    const res = await runPreview(buildPayload());
    if (res.error) setSendError(res.error.message);
  };

  const handleSendClick = async () => {
    setSendError(null);
    if (issues.length > 0) {
      setSendError(issues[0]);
      return;
    }
    const payload = buildPayload();
    const res = await runPreview(payload);
    if (res.error) {
      setSendError(res.error.message);
      return;
    }
    const pv = res.data;
    if (!pv) return;
    if (pv.errors.length > 0) {
      setSendError(`The server preview reported ${pv.errors.length} issue${pv.errors.length === 1 ? '' : 's'}: ${pv.errors.join(' · ')}`);
      return;
    }
    setReason('');
    setSendDialogError(null);
    setSendState({ payload, preview: pv });
  };

  const submitSend = async () => {
    if (!sendState || sending) return;
    setSending(true);
    setSendDialogError(null);
    try {
      const res = normalizeMailSend(
        await api<unknown>('/api/mail/send', {
          method: 'POST',
          body: { ...sendState.payload, confirm: 'SEND', reason: reason.trim() || undefined },
        }),
      );
      setSending(false);
      setSendState(null);
      setReason('');
      toast.push(
        `Delivered to ${fmtNumber(res.sent_to, true)} account${res.sent_to === 1 ? '' : 's'} · batch ${res.batch_id || '—'} · mail IDs ${
          res.mail_ids.length > 0 ? res.mail_ids.map((id) => `#${text(id)}`).join(', ') : '—'
        }`,
        'ok',
        'Mail sent',
      );
      resetComposer();
      history.reload(true);
    } catch (err) {
      setSendDialogError(toApiError(err).message);
      setSending(false);
    }
  };

  const onSubmitForm = (e: FormEvent) => {
    e.preventDefault();
    void handleSendClick();
  };

  const setRecipientMode = (next: RecipientMode) => {
    setMode(next);
    if (next === 'single' && recipients.length > 1) setRecipients(recipients.slice(0, 1));
  };

  const changeRecipients = (next: string[]) => {
    setRecipients(mode === 'single' ? next.slice(0, 1) : next);
  };

  const toggleExpanded = (key: string) => {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  /* --------------------------- derived view -------------------------- */
  const recipientSummary =
    mode === 'all'
      ? `Broadcast — every account receives this mail${accounts.length > 0 ? ` (${fmtNumber(accounts.length, true)} registered now, plus any created later)` : ', including accounts created later'}.`
      : recipients.length === 0
        ? mode === 'single'
          ? 'No account selected yet.'
          : 'No accounts selected yet.'
        : `${fmtNumber(recipients.length, true)} account${recipients.length === 1 ? '' : 's'} selected${mode === 'single' ? ' (individual delivery)' : ' (one mail each)'}.`;

  const recipientLine =
    mode === 'all'
      ? `To · All accounts${preview ? ` (${fmtNumber(preview.recipient_count, true)})` : ''}`
      : recipients.length === 0
        ? 'To · No recipient'
        : recipients.length === 1
          ? `To · ${recipients[0]}`
          : `To · ${fmtNumber(recipients.length, true)} accounts`;

  const resolvedById = new Map((preview?.attachments_resolved ?? []).map((a) => [text(a.item_id), a]));
  const previewTiles: MailTileItem[] = attachments.map((a) => {
    const key = text(a.item_id);
    const info = nameMap[itemKey(a.item_id)];
    const resolved = resolvedById.get(key);
    return {
      item_id: a.item_id,
      name: resolved?.name || info?.name || fallbackItemLabel(a.item_id),
      category: resolved?.category ?? info?.category ?? null,
      rarity: info?.rarity ?? null,
      count: a.count,
      icon_url: iconMap[key] ?? null,
    };
  });

  const header = (
    <PageHeader
      eyebrow={null}
      title="Sparrow Post"
      description="Compose in-game mail, check the delivery preview, and send with a typed confirmation. Every dispatch is audited and tracked to claim status."
      actions={
        staff ? (
          <div className="canon-actions">
            <button type="button" className="btn btn-sm" onClick={() => navigate('sparrow/welcome')}>
              <Icon name="mail" size={15} /> Welcome Mail
            </button>
            <button type="button" className="btn btn-sm" onClick={() => history.reload(true)} disabled={history.loading || capabilityBlocked}>
              <Icon name="refresh" size={15} />
              {history.loading && history.data ? 'Refreshing…' : 'Refresh history'}
            </button>
          </div>
        ) : undefined
      }
    />
  );

  if (!staff) {
    return (
      <div className="sparrow-page">
        {header}
        <AccessNotice required="owner, admin or game master">
          Mail preview, sending and delivery history require a staff role (owner, admin or game master).
        </AccessNotice>
      </div>
    );
  }

  return (
    <div className="sparrow-page">
      {header}
      <CapabilityNotice id="sparrow_post_mail" />

      <div className="sparrow-workspace">
        {/* ------------------------------ composer ----------------------------- */}
        <Card
          title="New dispatch"
          className="sp-compose"
          actions={<Pill tone={capabilityBlocked ? 'muted' : 'ok'} icon={capabilityBlocked ? 'ban' : 'send'}>{capabilityBlocked ? 'Unavailable' : 'Role allows send'}</Pill>}
        >
          {capabilityBlocked ? (
            <InlineAlert tone="warn" icon="ban" title="Sparrow Post is unavailable in this build">
              {mailFeature?.note || 'The backend reports the Sparrow Post mail capability as unavailable.'}
            </InlineAlert>
          ) : (
            <form className="composer sp-form" onSubmit={onSubmitForm}>
              {prefillNote ? (
                <InlineAlert tone="gold" compact icon="info" actions={<button type="button" className="btn btn-sm btn-ghost" onClick={() => setPrefillNote(null)}>Dismiss</button>}>
                  {prefillNote}
                </InlineAlert>
              ) : null}

              <fieldset className="plain-fieldset sp-section">
                <legend className="field-label sp-legend">
                  <span className="sp-index mono" aria-hidden="true">01</span>
                  <span className="sp-block-label">Recipients</span>
                </legend>
                <Segmented
                  ariaLabel="Recipient mode"
                  value={mode}
                  onChange={setRecipientMode}
                  options={[
                    { value: 'single', label: 'Individual' },
                    { value: 'multiple', label: 'Multiple' },
                    { value: 'all', label: 'All accounts' },
                  ]}
                />
                <div
                  className={cx(
                    'sp-recipient-state',
                    mode === 'all' && 'is-broadcast',
                    mode !== 'all' && recipients.length > 0 && 'is-ready',
                  )}
                  role="status"
                >
                  <Icon name={mode === 'all' ? 'users' : recipients.length > 0 ? 'check' : 'user'} size={14} />
                  <span className="sp-recipient-text">{recipientSummary}</span>
                  {mode !== 'all' && recipients.length > 0 ? (
                    <>
                      <span className="sp-recipient-count mono">{fmtNumber(recipients.length, true)}</span>
                      <button
                        type="button"
                        className="sp-clear-btn"
                        onClick={() => changeRecipients([])}
                        title="Remove all selected recipients"
                      >
                        Clear
                      </button>
                    </>
                  ) : null}
                </div>
                {mode === 'all' ? null : (
                  <div className="picker-block">
                    <AccountPicker
                      accounts={accounts}
                      loading={accountsState.loading}
                      error={accountsState.error}
                      onRetry={accountsState.reload}
                      selected={mode === 'single' ? recipients.slice(0, 1) : recipients}
                      onChange={changeRecipients}
                      multiple={mode === 'multiple'}
                      placeholder={mode === 'single' ? 'Search for an account…' : 'Search and add accounts…'}
                    />
                  </div>
                )}
              </fieldset>

              <div className="sp-section">
                <BlockHead index="02" title="Letter" />
                <Field label="Subject" htmlFor="mail-subject" required>
                  <input
                    id="mail-subject"
                    className="input"
                    type="text"
                    value={subject}
                    onChange={(e) => setSubject(e.target.value)}
                    maxLength={200}
                    placeholder="e.g. Supply dispatch"
                    autoComplete="off"
                  />
                </Field>

                <Field label="Message body" htmlFor="mail-body" hint={`${fmtNumber(body.length, true)} / 5,000 characters · optional · delivered verbatim in-game.`}>
                  <textarea
                    id="mail-body"
                    className="textarea"
                    rows={6}
                    value={body}
                    onChange={(e) => setBody(e.target.value)}
                    maxLength={5000}
                    placeholder="Write the message players will read in their Sparrow Post mailbox…"
                  />
                </Field>
              </div>

              <div className="sp-section">
                <BlockHead
                  index="03"
                  title="Attachments"
                  meta={<span className="field-count" title={`${attachments.length} attached`}>{attachments.length}</span>}
                >
                  <span className="sp-optional">Optional</span>
                  <div className="canon-actions">
                    <button type="button" className="btn btn-sm sp-browse-btn" onClick={openPicker}>
                      <Icon name="grid" size={14} /> Browse catalog
                    </button>
                    <button type="button" className="btn btn-sm sp-browse-btn" onClick={() => setSelectorOpen(true)}>
                      <Icon name="eye" size={14} /> Canonical selector
                    </button>
                  </div>
                </BlockHead>

                {attachments.length === 0 ? (
                  <div className="sp-enclose-empty">
                    <span className="sp-enclose-empty-icon" aria-hidden="true">
                      <Icon name="package" size={17} />
                    </span>
                    <span>No attachments yet. Browse the catalog or search by name to enclose items.</span>
                  </div>
                ) : (
                  <ul className="sp-attach-list" aria-label="Selected attachments">
                    {attachments.map((a) => {
                      const key = text(a.item_id);
                      const info = nameMap[itemKey(a.item_id)];
                      const label = info?.name || fallbackItemLabel(a.item_id);
                      return (
                        <li className="sp-attach-row" key={key}>
                          <ItemIcon
                            item={{
                              id: a.item_id,
                              name: label,
                              category: info?.category ?? null,
                              rarity: info?.rarity ?? null,
                              icon_url: iconMap[key] ?? null,
                            }}
                            size="sm"
                          />
                          <span className="sp-attach-main">
                            <span className="sp-attach-name" title={label}>{label}</span>
                            <span className="sp-attach-sub mono">
                              #{key}
                              {info?.category ? ` · ${titleCase(info.category)}` : ''}
                            </span>
                          </span>
                          <span className="sp-attach-qty" title="Quantity">
                            <NumberField
                              size="sm"
                              value={a.count}
                              onChange={(v) => setAttachmentCount(key, v ?? 1)}
                              integer
                              min={1}
                              max={9999}
                              ariaLabel={`Quantity for ${label}`}
                            />
                          </span>
                          <button
                            type="button"
                            className="icon-btn sp-attach-remove"
                            onClick={() => removeAttachment(key)}
                            aria-label={`Remove ${label} from attachments`}
                            title="Remove attachment"
                          >
                            <Icon name="close" size={14} />
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                )}

                <div className="attach-picker sp-quickadd">
                  <ItemPicker
                    placeholder="Search the catalog to attach an item…"
                    ariaLabel="Search catalog items to attach"
                    onPick={addAttachment}
                    excludeIds={attachments.map((a) => a.item_id)}
                  />
                </div>
              </div>

              <div className="sp-section sp-expiry">
                <BlockHead index="04" title="Expiry" meta={<span className="sp-optional">Optional</span>} />
                <label className="check check-line sp-expiry-toggle">
                  <input type="checkbox" checked={expiresEnabled} onChange={(e) => setExpiresEnabled(e.target.checked)} />
                  <span>Set an expiry</span>
                </label>
                {expiresEnabled ? (
                  <Field
                    label="Expires at"
                    htmlFor="mail-expiry"
                    error={expiryInvalid ? (expiresLocal ? 'Choose a time in the future.' : 'Pick a date and time.') : undefined}
                    className="mt-sm"
                  >
                    <input
                      id="mail-expiry"
                      className="input"
                      type="datetime-local"
                      value={expiresLocal}
                      min={msToLocalInput(Date.now())}
                      onChange={(e) => setExpiresLocal(e.target.value)}
                    />
                  </Field>
                ) : (
                  <p className="sp-hint">Without an expiry, mail stays claimable until removed.</p>
                )}
              </div>

              {sendError ? (
                <InlineAlert tone="danger" compact title="Not sent">
                  {sendError}
                </InlineAlert>
              ) : null}

              <div className="composer-actions sp-actions">
                <button type="submit" className="btn btn-primary" disabled={issues.length > 0 || previewLoading} title={issues[0] ?? 'Review and send this mail'}>
                  <Icon name="send" size={15} />
                  Review &amp; send…
                </button>
                <button type="button" className="btn" onClick={handlePreviewClick} disabled={!basicReady || previewLoading}>
                  {previewLoading ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="eye" size={15} />}
                  Refresh preview
                </button>
                <span className="composer-hint sp-actions-hint">
                  {issues.length > 0 ? issues[0] : 'A fresh server preview and a typed SEND confirmation are required before dispatch.'}
                </span>
              </div>
            </form>
          )}
        </Card>

        {/* ------------------------------ preview ------------------------------ */}
        <Card
          title="Delivery preview"
          className="sp-preview"
          actions={
            previewLoading ? (
              <span className="meta-stamp">
                <span className="spinner spinner-inline" aria-hidden="true" /> checking…
              </span>
            ) : previewStamp ? (
              <span className="meta-stamp">Checked {fmtRelative(previewStamp)}</span>
            ) : (
              <span className="meta-stamp">In-game mailbox</span>
            )
          }
        >
          {capabilityBlocked ? (
            <p className="muted-text">Preview is unavailable while the Sparrow Post capability is blocked.</p>
          ) : (
            <>
              <article className={cx('sp-postcard', preview && preview.errors.length > 0 && 'has-errors')} aria-label="In-game mail preview">
                <header className="sp-postcard-head">
                  <div className="sp-postcard-brand">
                    <span className="sp-postcard-title">Sparrow Post</span>
                    <span className="sp-postcard-from">Sender · Sparrow Post</span>
                  </div>
                  <div className="sp-postcard-corner">
                    <span className="sp-postcard-to">{recipientLine}</span>
                    <span className="sp-postcard-time">Delivered on send</span>
                  </div>
                </header>

                <div className="sp-postcard-letter">
                  <h3 className={cx('sp-postcard-subject', !subject.trim() && 'is-empty')}>{subject.trim() || 'Subject line'}</h3>
                  <div className={cx('sp-postcard-body', !body && 'is-empty')}>
                    {body || 'Your message appears here exactly as players will read it in their mailbox.'}
                  </div>
                </div>

                {previewTiles.length > 0 ? (
                  <div className="sp-postcard-enclosed">
                    <span className="sp-enclosed-label">
                      <Icon name="gift" size={12} />
                      Enclosed · {previewTiles.length}
                    </span>
                    <MailItemTiles items={previewTiles} label="Preview of attached items" />
                  </div>
                ) : null}

                <footer className="sp-postcard-foot">
                  <span className="sp-postcard-expiry">
                    <Icon name="clock" size={13} />
                    {expiresEnabled
                      ? expiresMs !== null && !expiryInvalid
                        ? `Expires ${fmtDateTime(expiresMs)}`
                        : 'Expiry needs a valid future time'
                      : 'No expiry — claimable until removed'}
                  </span>
                  <span className="sp-seal" title="BLUEPRINT seal — applied when the mail is dispatched">
                    <span className="sp-seal-wax" aria-hidden="true">
                      <BrandEmblem size={22} />
                    </span>
                    <span className="sp-seal-text" aria-hidden="true">
                      <span className="sp-seal-line">Sealed on send</span>
                      <span className="sp-seal-sub mono">BLUEPRINT</span>
                    </span>
                  </span>
                </footer>
              </article>

              <div className="sp-checks-block">
                <span className="mini-label sp-checks-label">Dispatch checks</span>
                <ul className="sp-checks" aria-label="Dispatch checks">
                  <ChecklistRow ok={mode === 'all' || recipients.length > 0} label="Recipients chosen" detail={mode === 'all' ? 'All accounts' : `${recipients.length} selected`} />
                  <ChecklistRow
                    ok={subject.trim().length > 0 && subject.trim().length <= 200}
                    label="Subject written (max 200)"
                    detail={subject.trim().length === 0 ? 'Required' : `${subject.trim().length} / 200`}
                  />
                  <ChecklistRow ok={body.length <= 5000} label="Message body (max 5,000)" detail={`${fmtNumber(body.length, true)} / 5,000`} />
                  <ChecklistRow
                    ok={attachments.every((a) => Number.isInteger(a.count) && a.count >= 1 && a.count <= 9999)}
                    label="Attachment quantities valid (1–9,999)"
                    detail={`${attachments.length} attached`}
                  />
                  <ChecklistRow
                    ok={!expiryInvalid}
                    label="Expiry valid"
                    detail={expiresEnabled ? (expiresMs !== null && !expiryInvalid ? fmtDateTime(expiresMs) : 'invalid') : 'no expiry'}
                  />
                </ul>
              </div>

              {previewError ? <ErrorState compact error={previewError} title="Preview request failed" onRetry={() => void handlePreviewClick()} /> : null}

              {!previewError && !preview && !previewLoading ? (
                <p className="sp-hint sp-hint-info">
                  <Icon name="info" size={13} /> Server validation runs automatically once recipients and a subject are set.
                </p>
              ) : null}

              {preview ? (
                <div className="sp-server-result">
                  {!previewFresh ? (
                    <p className="sp-stale">
                      <Icon name="clock" size={13} /> The composer changed — the server check refreshes automatically.
                    </p>
                  ) : null}

                  <div className="sp-server-recipients">
                    <span className="sp-server-count">
                      <strong className="mono">{fmtNumber(preview.recipient_count, true)}</strong> recipient{preview.recipient_count === 1 ? '' : 's'}
                    </span>
                    {preview.recipients.length > 0 ? (
                      <div className="chip-row">
                        {preview.recipients.slice(0, 8).map((r) => (
                          <span className="chip mono" key={r}>
                            {r}
                          </span>
                        ))}
                        {preview.recipients.length > 8 ? <span className="dv-more">+{preview.recipients.length - 8} more</span> : null}
                      </div>
                    ) : null}
                  </div>

                  {preview.errors.length > 0 ? (
                    <InlineAlert tone="danger" compact title={`Server check reported ${preview.errors.length} issue${preview.errors.length === 1 ? '' : 's'}`}>
                      <ul className="plain-list">
                        {preview.errors.map((e, i) => (
                          <li key={i}>{e}</li>
                        ))}
                      </ul>
                    </InlineAlert>
                  ) : (
                    <InlineAlert tone="ok" compact icon="check">
                      Server check passed — this mail is ready for a typed SEND confirmation.
                    </InlineAlert>
                  )}
                </div>
              ) : null}
            </>
          )}
        </Card>

        {/* ------------------------------ history ------------------------------ */}
        <Card
          title="Delivery history"
          className="sp-history"
          actions={
            <span className="meta-stamp">
              {deliveries.length} batch{deliveries.length === 1 ? '' : 'es'}
            </span>
          }
        >
          {capabilityBlocked ? (
            <InlineAlert tone="warn" icon="ban" compact title="Delivery history unavailable">
              The backend reports the Sparrow Post mail capability as unavailable.
            </InlineAlert>
          ) : history.error && !history.data ? (
            <ErrorState error={history.error} onRetry={() => history.reload(false)} title="Could not load delivery history" />
          ) : history.loading && !history.data ? (
            <SkeletonRows rows={4} />
          ) : deliveries.length === 0 ? (
            <EmptyState icon="inbox" title="No admin mail has been sent yet" hint="Sent batches appear here with their recipients, attachments and per-recipient claim status." />
          ) : (
            <div className="sp-history-stack">
              {history.error ? (
                <InlineAlert tone="warn" compact>
                  Refresh failed — showing the last successful history: {history.error.message}
                </InlineAlert>
              ) : null}
              <ul className="sp-dispatch-list">
                {deliveries.map((d, i) => {
                  const key = `${d.batch_id}-${i}`;
                  const open = expanded.has(key);
                  const claimedCount = d.claims.filter((c) => c.claimed).length;
                  const deletedCount = d.claims.filter((c) => c.deleted).length;
                  const claimTotal = d.claims.length || d.recipient_count;
                  return (
                    <li className={cx('sp-dispatch', open && 'is-open')} key={key}>
                      <div className="sp-dispatch-head">
                        <div className="sp-dispatch-main">
                          <div className="sp-dispatch-subject">{d.subject || '(no subject)'}</div>
                          <div className="sp-dispatch-meta">
                            <time dateTime={new Date(d.created_at_ms).toISOString()} title={fmtDateTime(d.created_at_ms)}>
                              {fmtDateTime(d.created_at_ms)}
                            </time>
                            <span className="sep">·</span>
                            <span>
                              by <span className="mono">{d.created_by || '—'}</span>
                            </span>
                            <span className="sep">·</span>
                            <span className="mono">batch {d.batch_id || '—'}</span>
                          </div>
                          <div className="pill-row sp-dispatch-pills">
                            <Pill tone="muted" icon="users">
                              {fmtNumber(d.recipient_count, true)} recipient{d.recipient_count === 1 ? '' : 's'}
                            </Pill>
                            <Pill tone={claimedCount > 0 && claimedCount >= claimTotal ? 'ok' : claimedCount > 0 ? 'gold' : 'muted'} dot>
                              {fmtNumber(claimedCount, true)} / {fmtNumber(claimTotal, true)} claimed
                            </Pill>
                            {deletedCount > 0 ? <Pill tone="muted">{fmtNumber(deletedCount, true)} deleted</Pill> : null}
                            {d.expires_at_ms ? (
                              <Pill tone={d.expires_at_ms < Date.now() ? 'warn' : 'muted'} icon="clock">
                                {d.expires_at_ms < Date.now() ? 'Expired' : 'Expires'} {fmtDateTime(d.expires_at_ms)}
                              </Pill>
                            ) : (
                              <Pill tone="muted" icon="clock">
                                No expiry
                              </Pill>
                            )}
                            {d.attachments.length > 0 ? (
                              <Pill tone="gold" icon="gift">
                                {d.attachments.length} attachment{d.attachments.length === 1 ? '' : 's'}
                              </Pill>
                            ) : null}
                          </div>
                        </div>
                        <button
                          type="button"
                          className={cx('btn btn-sm sp-dispatch-toggle', open && 'is-open')}
                          onClick={() => toggleExpanded(key)}
                          aria-expanded={open}
                        >
                          {open ? 'Hide details' : 'Details & claims'}
                          <Icon name={open ? 'chevronDown' : 'chevronRight'} size={14} />
                        </button>
                      </div>

                      {open ? (
                        <div className="sp-dispatch-detail">
                          {d.body ? <pre className="sp-mail-body">{d.body}</pre> : <p className="muted-text small">This mail has no body.</p>}

                          {d.attachments.length > 0 ? (
                            <div>
                              <span className="mini-label">Attachments</span>
                              <MailItemTiles
                                label="Attachments on this delivery"
                                items={d.attachments.map((a) => {
                                  const info = nameMap[itemKey(a.item_id)];
                                  return {
                                    item_id: a.item_id,
                                    name: a.name || info?.name || fallbackItemLabel(a.item_id),
                                    category: info?.category ?? null,
                                    rarity: info?.rarity ?? null,
                                    count: a.count,
                                    icon_url: iconMap[text(a.item_id)] ?? null,
                                  };
                                })}
                              />
                            </div>
                          ) : null}

                          <div>
                            <span className="mini-label">Per-recipient claims ({d.claims.length})</span>
                            {d.claims.length === 0 ? (
                              <p className="muted-text small">No claim records have been derived for this batch yet. Claims appear once recipients receive or claim the mail in-game.</p>
                            ) : (
                              <div className="table-wrap table-scroll-sm">
                                <table className="table table-compact">
                                  <thead>
                                    <tr>
                                      <th scope="col">Account</th>
                                      <th scope="col">Mail ID</th>
                                      <th scope="col">Claimed</th>
                                      <th scope="col">Deleted</th>
                                    </tr>
                                  </thead>
                                  <tbody>
                                    {d.claims.map((c, ci) => (
                                      <tr key={`${c.account}-${text(c.mail_id)}-${ci}`}>
                                        <td className="mono">{c.account || '—'}</td>
                                        <td className="mono">#{text(c.mail_id)}</td>
                                        <td>
                                          <Pill tone={c.claimed ? 'ok' : 'muted'} dot>
                                            {c.claimed ? 'Claimed' : 'Unclaimed'}
                                          </Pill>
                                        </td>
                                        <td>{c.deleted ? <Pill tone="muted">Deleted</Pill> : <span className="dv-empty">No</span>}</td>
                                      </tr>
                                    ))}
                                  </tbody>
                                </table>
                              </div>
                            )}
                          </div>

                          {d.recipients.length > 0 ? (
                            <div>
                              <span className="mini-label">Recipients</span>
                              <div className="chip-row">
                                {d.recipients.slice(0, 30).map((r) => (
                                  <span className="chip mono" key={r}>
                                    {r}
                                  </span>
                                ))}
                                {d.recipients.length > 30 ? <span className="dv-more">+{d.recipients.length - 30} more</span> : null}
                              </div>
                            </div>
                          ) : null}
                        </div>
                      ) : null}
                    </li>
                  );
                })}
              </ul>
            </div>
          )}
        </Card>
      </div>

      {pickerOpen ? (
        <AttachmentBrowser attachedKeys={attachedKeys} onClose={() => setPickerOpen(false)} onAdd={addSelectedItems} />
      ) : null}

      <ConfirmDialog
        open={sendState !== null}
        eyebrow="Sparrow Post"
        title={sendState ? `Send “${sendState.payload.subject}”?` : 'Send mail?'}
        confirmWord="SEND"
        confirmLabel="Send mail"
        busy={sending}
        error={sendDialogError}
        onCancel={() => {
          if (!sending) {
            setSendState(null);
            setSendDialogError(null);
          }
        }}
        onConfirm={() => void submitSend()}
        size="md"
      >
        {sendState ? (
          <div className="stack-sm sp-confirm">
            <div className="confirm-summary">
              <div className="confirm-row">
                <span className="mini-label">Recipients</span>
                <span className="confirm-strong">
                  {fmtNumber(sendState.preview.recipient_count, true)} account{sendState.preview.recipient_count === 1 ? '' : 's'}
                  {sendState.payload.recipients === 'all' ? ' (all accounts)' : ''}
                </span>
                {sendState.preview.recipients.length > 0 ? (
                  <div className="chip-row">
                    {sendState.preview.recipients.slice(0, 12).map((r) => (
                      <span className="chip mono" key={r}>
                        {r}
                      </span>
                    ))}
                    {sendState.preview.recipients.length > 12 ? <span className="dv-more">+{sendState.preview.recipients.length - 12} more</span> : null}
                  </div>
                ) : null}
              </div>
              <div className="confirm-row">
                <span className="mini-label">Attachments</span>
                {sendState.preview.attachments_resolved.length === 0 ? (
                  <span className="muted-text">None</span>
                ) : (
                  <span className="confirm-strong">
                    {sendState.preview.attachments_resolved
                      .map((a) => `${a.name || fallbackItemLabel(a.item_id)} ×${a.count}`)
                      .join(' · ')}
                  </span>
                )}
              </div>
              <div className="confirm-row">
                <span className="mini-label">Expiry</span>
                <span>{sendState.payload.expires_at_ms ? fmtDateTime(sendState.payload.expires_at_ms) : 'No expiry — claimable until removed'}</span>
              </div>
            </div>

            <div className="panel-inset">
              <span className="mini-label">Message</span>
              <pre className="sp-mail-body">{sendState.payload.body}</pre>
            </div>

            <Field label="Reason (optional)" htmlFor="sparrow-reason" hint="Recorded on the audit entry for this dispatch.">
              <input id="sparrow-reason" className="input" type="text" value={reason} onChange={(e) => setReason(e.target.value)} maxLength={200} placeholder="e.g. Event reward delivery" autoComplete="off" />
            </Field>

            <InlineAlert tone="info" compact icon="send">
              Mail is delivered through the in-game Sparrow Post mailbox protocol. Dispatch is audited and cannot be recalled once sent.
            </InlineAlert>
          </div>
        ) : null}
      </ConfirmDialog>

      <EntitySelector
        open={selectorOpen}
        onClose={() => setSelectorOpen(false)}
        onSelect={onSelectCanonical}
        title="Add canonical item or character to Sparrow Post"
      />
    </div>
  );
}

function BlockHead({ index, title, meta, children }: { index: string; title: string; meta?: ReactNode; children?: ReactNode }) {
  return (
    <div className="sp-block-head">
      <div className="sp-block-title">
        <span className="sp-index mono" aria-hidden="true">
          {index}
        </span>
        <span className="sp-block-label">{title}</span>
        {meta}
      </div>
      {children ? <div className="sp-block-tools">{children}</div> : null}
    </div>
  );
}

function ChecklistRow({ ok, label, detail }: { ok: boolean; label: string; detail?: string }) {
  return (
    <li className={cx('sp-check-row', ok ? 'is-ok' : 'is-todo')}>
      <span className="sp-check-mark" aria-hidden="true">
        <Icon name={ok ? 'check' : 'minus'} size={12} strokeWidth={2.2} />
      </span>
      <span className="sp-check-label">{label}</span>
      {detail ? <span className="sp-check-detail">{detail}</span> : null}
    </li>
  );
}

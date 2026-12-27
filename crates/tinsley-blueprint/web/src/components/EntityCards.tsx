import { useEffect, useMemo, useRef, useState } from 'react';
import { cx, toNum } from '../format';
import { Icon } from './Icons';
import { safeIconUrl, rarityLabel, rarityTone } from './CatalogBits';
import type { EntityRecord, EntityVariant, MemberArtwork, SetEffectConflict, SetEffectInfo } from './EntitySelector';

/* ------------------------------------------------------------------ */
/* Shared display helpers                                             */
/* ------------------------------------------------------------------ */

export function entityName(e: EntityRecord): string {
  return (e.display_name || e.name || `Item #${e.id}`).toString();
}

export function variantName(e: EntityRecord, v?: EntityVariant | null): string {
  return (v?.display_name || v?.name || entityName(e)).toString();
}

export function cleanText(value: string | null | undefined): string {
  return (value ?? '').replace(/\r/g, '').replace(/\s+/g, ' ').trim();
}

export function kindLabel(e: EntityRecord): string {
  switch (e.kind) {
    case 'character':
      return 'Character';
    case 'epiphany':
      return 'Epiphany';
    case 'implement_piece':
      return 'Implement';
    case 'implement_set':
      return 'Equipment set';
    default:
      return '';
  }
}

/** Short category-appropriate subtitle with redundant labels removed. */
export function entitySubtitle(e: EntityRecord): string {
  const kind = kindLabel(e);
  if (e.kind === 'implement_piece') {
    const slot = e.slot_label || e.subtitle?.split('·')[0]?.trim() || '';
    const set = e.set_name || '';
    return [slot, set].filter(Boolean).join(' · ');
  }
  if (e.kind === 'character') return '';
  const sub = cleanText(e.subtitle);
  if (!sub) return '';
  const lower = sub.toLowerCase();
  if (lower === (e.category || '').replace(/_/g, ' ').toLowerCase()) return '';
  if (lower === kind.toLowerCase()) return '';
  return sub;
}

export function entityCategoryLabel(e: EntityRecord): string {
  const kind = kindLabel(e);
  if (kind) return kind;
  const raw = e.category || '';
  return raw.replace(/_/g, ' ').replace(/^\w/, (c) => c.toUpperCase());
}

export function grantableVariants(e: EntityRecord): EntityVariant[] {
  return (e.variants ?? []).filter((v) => v.grantable);
}

/** Best representative artwork: character bust acquisition art when available. */
export function primaryArtwork(e: EntityRecord): { url: string | null; variant: EntityVariant | null } {
  const vs = grantableVariants(e);
  if (e.kind === 'character') {
    const bust = vs.find((v) => safeIconUrl(v.icon_url));
    if (bust) return { url: safeIconUrl(bust.icon_url), variant: bust };
  }
  if (e.kind === 'implement_set') {
    const member = (e.member_artwork ?? []).find((m) => safeIconUrl(m.icon_url));
    const own = safeIconUrl(member?.icon_url ?? e.icon_url);
    if (own) return { url: own, variant: vs[0] ?? null };
  }
  const own = safeIconUrl(e.icon_url);
  const v = (vs.find((x) => safeIconUrl(x.icon_url)) ?? e.variants?.find((x) => safeIconUrl(x.icon_url))) ?? null;
  return { url: own ?? safeIconUrl(v?.icon_url), variant: v };
}

export function rarityRangeText(e: EntityRecord): string {
  const nums = Array.from(
    new Set(
      grantableVariants(e)
        .map((v) => toNum(v.rarity))
        .filter((n): n is number => n !== null && n > 0),
    ),
  ).sort((a, b) => a - b);
  if (nums.length === 0) {
    const declared = (e.rarity_range ?? []).map((n) => toNum(n)).filter((n): n is number => n !== null && n > 0).sort((a, b) => a - b);
    if (declared.length === 1) return `Rarity ${declared[0]}`;
    if (declared.length > 1) return `Rarity ${declared[0]}–${declared[declared.length - 1]}`;
    return rarityLabel(toNum(e.rarity));
  }
  if (nums.length === 1) return `Rarity ${nums[0]}`;
  return `Rarity ${nums[0]}–${nums[nums.length - 1]}`;
}

export function memberArtwork(e: EntityRecord): MemberArtwork[] {
  return Array.isArray(e.member_artwork) ? e.member_artwork : [];
}

export function memberArtworkUrls(e: EntityRecord, pieceArtwork?: Record<string, string | null>): string[] {
  const direct = memberArtwork(e)
    .map((m) => safeIconUrl(m.icon_url))
    .filter((u): u is string => Boolean(u));
  if (direct.length > 0) return direct;
  return (e.pieces ?? [])
    .map((pid) => safeIconUrl(pieceArtwork?.[pid]))
    .filter((u): u is string => Boolean(u));
}

export interface VariantEffectInfo {
  label: string;
  text: string | null;
  unresolved: boolean;
  note: string;
}

/** Shared authoritative variant effect presentation helper. */
export function variantEffectInfo(entity: EntityRecord | null | undefined, variant: EntityVariant | null | undefined): VariantEffectInfo {
  const kind = entity?.kind;
  const status = variant?.description_status;
  if (!variant) return { label: 'Effect', text: null, unresolved: false, note: '' };
  if (status === 'invalid_params' || status === 'unresolved_params') {
    const why = status === 'invalid_params'
      ? 'authored parameter values are incompatible with the localized text template'
      : 'authored effect parameters are missing for this record';
    return {
      label: kind === 'epiphany' ? 'Epiphany effect' : 'Effect',
      text: null,
      unresolved: true,
      note: `Effect values unresolved: ${why}. Raw template and parameters remain available in Technical details.`,
    };
  }
  let txt = cleanText(variant.description_resolved || '');
  if (!txt) {
    if (status === 'no_text') return { label: 'Effect', text: null, unresolved: false, note: '' };
    txt = cleanText(variant.description_preview || '');
    if (!txt) return {
      label: kind === 'epiphany' ? 'Epiphany effect' : 'Effect',
      text: null,
      unresolved: true,
      note: 'Effect values unresolved: no resolved authored description is available for this variant.',
    };
  }
  if (kind === 'implement_piece') {
    const stripped = txt.replace(/^.*?\((?:Head|Neck|Secondary Weapon|Accessory)\)\s*/i, '').trim();
    if (/^Set of 4:/i.test(stripped)) {
      return { label: 'Conditional 4-piece set bonus', text: stripped, unresolved: false, note: 'Equipment pieces carry the set bonus description; individual base stats are listed separately.' };
    }
    return { label: 'Individual equipment effect', text: stripped, unresolved: false, note: '' };
  }
  if (kind === 'epiphany') return { label: 'Epiphany effect', text: txt, unresolved: false, note: '' };
  return { label: 'Effect', text: txt, unresolved: false, note: '' };
}

export interface SetEffectPresentation {
  label: string;
  text: string | null;
  unresolved: boolean;
  note: string;
  conflicts: SetEffectConflict[];
}

/** One authoritative set-level effect, derived from member equipment variants. */
export function setEffectInfo(entity: EntityRecord | null | undefined): SetEffectPresentation {
  if (!entity) return { label: '4-piece set bonus', text: null, unresolved: false, note: '', conflicts: [] };
  const se: SetEffectInfo | null | undefined = entity.set_effect;
  const conflicts = se?.conflicts ?? entity.effect_conflicts ?? [];
  if (se && se.status === 'unresolved') {
    return {
      label: '4-piece set bonus',
      text: null,
      unresolved: true,
      note: `Set bonus unresolved: ${(se.issues ?? ['member equipment variants do not agree on one effect definition']).join('; ')}.`,
      conflicts,
    };
  }
  const text = cleanText(se?.resolved ?? entity.summary ?? '');
  if (!text) {
    return {
      label: '4-piece set bonus',
      text: null,
      unresolved: entity.summary_status === 'invalid_params' || entity.summary_status === 'unresolved_params',
      note: 'No verified authored set bonus is available for this set.',
      conflicts,
    };
  }
  return {
    label: '4-piece set bonus',
    text,
    unresolved: false,
    note: se?.source === 'member_equipment_variant_consensus' ? 'Derived from the verified member equipment variants (same effect across all authored rarity/level combinations).' : '',
    conflicts,
  };
}

export function availableRarities(e: EntityRecord): number[] {
  return Array.from(
    new Set(grantableVariants(e).map((v) => toNum(v.rarity)).filter((n): n is number => n !== null && n > 0)),
  ).sort((a, b) => a - b);
}

/* ------------------------------------------------------------------ */
/* Statistics presentation                                            */
/* ------------------------------------------------------------------ */

export interface HumanStat {
  key: string;
  label: string;
  value: number;
  display: string;
  percent: boolean;
  group: 'main' | 'sub';
}

const STAT_LABELS: Record<string, string> = {
  ATK_Add: 'ATK',
  MAXHP_Add: 'Max HP',
  DEF_Add: 'DEF',
  ATK_Multi: 'ATK',
  MAXHP_Multi: 'Max HP',
  DEF_Multi: 'DEF',
  Liquid_AbsorbRate: 'Ultimate Charge Efficiency',
  ATK_CriticalChance: 'CRIT Rate',
  ATK_CriticalDamage: 'CRIT DMG',
  ATK_Abn_CriticalChance: 'Abn CRIT Rate',
  ATK_Abn_CriticalDamage: 'Abn CRIT DMG',
  ATK_NonBreakDamage: 'Non-Break DMG Bonus',
  ATK_Damage_Add_Rate: 'DMG Bonus',
  ATK_Heal_Add_Rate: 'Healing Bonus',
  ATK_FireDamage_Add_Rate: 'Fire DMG Bonus',
  ATK_ThunderDamage_Add_Rate: 'Thunder DMG Bonus',
  ATK_SilverDamage_Add_Rate: 'Silver DMG Bonus',
  ATK_GravityDamage_Add_Rate: 'Gravity DMG Bonus',
  ATK_RadiationDamage_Add_Rate: 'Radiation DMG Bonus',
  ATK_Pursue_BreakDEF: 'Break Exploit',
};

function statLabel(key: string): string {
  if (STAT_LABELS[key]) return STAT_LABELS[key];
  return key
    .replace(/_/g, ' ')
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .replace(/\bAdd\b/gi, '')
    .replace(/\s+/g, ' ')
    .trim();
}

function isPercentKey(key: string): boolean {
  if (key === 'ATK_Pursue_BreakDEF') return false;
  if (key === 'Liquid_AbsorbRate') return true;
  return /(_Multi|_Rate|CriticalChance|CriticalDamage|NonBreakDamage|_Add_Rate)$/.test(key) || /_Rate_/.test(key);
}

function formatNumber(n: number): string {
  if (!Number.isFinite(n)) return '—';
  const rounded = Math.round(n * 100) / 100;
  return Number.isInteger(rounded) ? rounded.toLocaleString('en-US') : rounded.toFixed(2).replace(/\.0+$/, '').replace(/(\.\d*[1-9])0+$/, '$1');
}

interface RawStatEntry {
  attr?: string;
  raw_value?: number;
  scale?: number | null;
  refine_id?: number | null;
}

/**
 * Convert authored stat rows into readable values.
 * - Equipment main stats carry an authored scale: value = raw_value * scale / 10000
 *   (verified against the authored records and the set totals shown in the reference).
 * - Equipment secondary stats and Epiphany stats are raw authored values; percent
 *   attributes are stored in hundredths of a percent.
 */
export function humanStats(v: EntityVariant): HumanStat[] {
  const out: HumanStat[] = [];
  const stats = v.stats as { main_attrs?: unknown[]; sub_attrs?: unknown[] } | null | undefined;
  if (!stats) return out;
  const push = (group: 'main' | 'sub', attr: string, raw: number, scale?: number | null) => {
    if (!attr || !Number.isFinite(raw)) return;
    const percent = isPercentKey(attr);
    let value: number;
    if (group === 'main' && v.record_type === 'implement_piece' && typeof scale === 'number' && scale > 0) {
      value = (raw * scale) / 10000;
    } else if (percent) {
      value = raw / 100;
    } else {
      value = raw;
    }
    out.push({
      key: `${group}:${attr}`,
      label: statLabel(attr),
      value,
      display: percent ? `${formatNumber(value)}%` : formatNumber(value),
      percent,
      group,
    });
  };
  for (const entry of stats.main_attrs ?? []) {
    if (Array.isArray(entry)) {
      push('main', String(entry[0] ?? ''), Number(entry[1]));
    } else if (entry && typeof entry === 'object') {
      const o = entry as RawStatEntry;
      push('main', String(o.attr ?? ''), Number(o.raw_value), o.scale ?? null);
    }
  }
  for (const entry of stats.sub_attrs ?? []) {
    if (Array.isArray(entry)) {
      push('sub', String(entry[0] ?? ''), Number(entry[1]));
    } else if (entry && typeof entry === 'object') {
      const o = entry as RawStatEntry;
      push('sub', String(o.attr ?? ''), Number(o.raw_value), o.scale ?? null);
    }
  }
  return out;
}

export function statText(row: HumanStat): string {
  return `${row.label} +${row.display}`;
}

export function aggregateStats(variants: EntityVariant[]): { rows: HumanStat[]; totalItems: number } {
  const map = new Map<string, HumanStat>();
  let totalItems = 0;
  for (const v of variants) {
    const rows = humanStats(v);
    if (rows.length === 0) continue;
    totalItems += 1;
    for (const r of rows) {
      // Combined base statistics merge main and secondary contributions of the
      // same readable stat (e.g. flat ATK from a Neck main stat and a Head sub stat).
      const mergedKey = `${r.percent ? 'pct' : 'flat'}:${r.label}`;
      const existing = map.get(mergedKey);
      if (existing) {
        existing.value += r.value;
        existing.display = r.percent ? `${formatNumber(existing.value)}%` : formatNumber(existing.value);
      } else {
        map.set(mergedKey, { ...r, key: mergedKey });
      }
    }
  }
  const order = (k: string) => (k.startsWith('pct:') ? 1 : 0);
  return { rows: Array.from(map.values()).sort((a, b) => order(a.key) - order(b.key) || a.label.localeCompare(b.label)), totalItems };
}

/* ------------------------------------------------------------------ */
/* Artwork                                                            */
/* ------------------------------------------------------------------ */

export function EntityArt({
  url,
  name,
  rarity,
  className,
  portrait,
  montage,
}: {
  url?: string | null;
  name: string;
  rarity?: number | null;
  className?: string;
  portrait?: boolean;
  montage?: (string | null | undefined)[];
}) {
  const src = safeIconUrl(url);
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [src]);
  const tone = rarityTone(rarity);
  if (montage && montage.length > 0) {
    return (
      <span className={cx('canon-art', 'canon-art-montage', `rarity-${tone}`, className)} aria-hidden="true">
        {montage.slice(0, 4).map((m, i) => {
          const mu = safeIconUrl(m);
          return (
            <span className="canon-montage-cell" key={i}>
              {mu ? <img src={mu} alt="" loading="lazy" /> : <Icon name="package" size={18} />}
            </span>
          );
        })}
      </span>
    );
  }
  return (
    <span className={cx('canon-art', `rarity-${tone}`, portrait && 'is-portrait', className)} aria-hidden="true">
      {src && !failed ? (
        <img src={src} alt="" loading="eager" decoding="async" draggable={false} onError={() => setFailed(true)} />
      ) : (
        <span className="canon-art-fallback">
          <span className="canon-art-monogram">{name.trim().slice(0, 2).toUpperCase() || '??'}</span>
          <span className="canon-art-missing">No artwork</span>
        </span>
      )}
    </span>
  );
}

/* ------------------------------------------------------------------ */
/* Equipment set artwork: verified member equipment composition       */
/* ------------------------------------------------------------------ */

function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = useState<boolean>(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return false;
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  });
  useEffect(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return;
    const mq = window.matchMedia('(prefers-reduced-motion: reduce)');
    const onChange = () => setReduced(mq.matches);
    onChange();
    if (mq.addEventListener) mq.addEventListener('change', onChange);
    else mq.addListener(onChange);
    return () => {
      if (mq.removeEventListener) mq.removeEventListener('change', onChange);
      else mq.removeListener(onChange);
    };
  }, []);
  return reduced;
}

export function SetArtworkComposition({
  entity,
  pieceArtwork,
  className,
}: {
  entity: EntityRecord;
  pieceArtwork?: Record<string, string | null>;
  className?: string;
}) {
  const urls = memberArtworkUrls(entity, pieceArtwork).slice(0, 4);
  if (urls.length === 0) {
    return (
      <span className={cx('set-header-composition', 'is-fallback', className)} aria-hidden="true">
        <EntityArt url={primaryArtwork(entity).url} name={entityName(entity)} rarity={entity.rarity} />
      </span>
    );
  }
  const cells: (string | null)[] = [...urls];
  while (cells.length < 4) cells.push(null);
  return (
    <span className={cx('set-header-composition', className)} aria-hidden="true">
      {cells.map((url, i) => (
        <span className="set-header-composition-cell" key={i}>
          {url ? (
            <EntityArt url={url} name={entityName(entity)} rarity={entity.rarity} />
          ) : (
            <span className="canon-art set-header-composition-empty">
              <Icon name="package" size={18} />
            </span>
          )}
        </span>
      ))}
    </span>
  );
}

/** Rotating member artwork for equipment set cards (restrained crossfade). */
export function RotatingSetArt({
  entity,
  urls,
  compact,
  className,
}: {
  entity: EntityRecord;
  urls: string[];
  compact?: boolean;
  className?: string;
}) {
  const reduced = usePrefersReducedMotion();
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const [inView, setInView] = useState(true);
  const [paused, setPaused] = useState(false);
  const [index, setIndex] = useState(0);
  const animate = !compact && !reduced && urls.length > 1;

  useEffect(() => {
    if (!animate) return;
    const node = wrapRef.current;
    if (!node) {
      setInView(true);
      return;
    }
    let raf = 0;
    const measure = () => {
      const r = node.getBoundingClientRect();
      const vh = window.innerHeight || document.documentElement.clientHeight || 0;
      setInView(r.bottom > 0 && r.top < vh);
    };
    const onScroll = () => {
      if (raf) return;
      raf = window.requestAnimationFrame(() => {
        raf = 0;
        measure();
      });
    };
    measure();
    document.addEventListener('scroll', onScroll, { passive: true, capture: true });
    window.addEventListener('resize', onScroll, { passive: true });
    let obs: IntersectionObserver | undefined;
    if (typeof IntersectionObserver !== 'undefined') {
      obs = new IntersectionObserver(
        (entries) => {
          const e = entries[0];
          if (e) setInView(e.isIntersecting && e.intersectionRatio > 0.05);
        },
        { threshold: [0, 0.05, 0.25] },
      );
      obs.observe(node);
    }
    return () => {
      if (raf) window.cancelAnimationFrame(raf);
      document.removeEventListener('scroll', onScroll, true);
      window.removeEventListener('resize', onScroll);
      obs?.disconnect();
    };
  }, [animate]);

  useEffect(() => {
    if (!animate || !inView || paused) return;
    let h = 0;
    for (let i = 0; i < entity.id.length; i += 1) h = (h * 31 + entity.id.charCodeAt(i)) >>> 0;
    const initialDelay = 420 + (h % 9) * 170;
    const period = 3600 + (h % 4) * 110;
    let interval: number | undefined;
    const starter = window.setTimeout(() => {
      setIndex((h + 1) % urls.length);
      interval = window.setInterval(() => {
        const node = wrapRef.current;
        if (node) {
          const r = node.getBoundingClientRect();
          const vh = window.innerHeight || document.documentElement.clientHeight || 0;
          if (r.bottom <= 0 || r.top >= vh) return;
        }
        setIndex((i) => (i + 1) % urls.length);
      }, period);
    }, initialDelay);
    return () => {
      window.clearTimeout(starter);
      if (interval !== undefined) window.clearInterval(interval);
    };
  }, [animate, inView, paused, entity.id, urls.length]);

  useEffect(() => {
    if (!animate) setIndex(0);
    else if (index >= urls.length) setIndex(0);
  }, [animate, index, urls.length]);

  if (!animate || urls.length <= 1) {
    if (urls.length > 1) return <EntityArt montage={urls} name={entityName(entity)} rarity={entity.rarity} className={cx('ce-set-montage', className)} />;
    return <EntityArt url={urls[0] ?? primaryArtwork(entity).url} name={entityName(entity)} rarity={entity.rarity} className={className} />;
  }

  return (
    <div
      ref={wrapRef}
      className={cx('ce-set-rotator', paused && 'is-paused', !inView && 'is-offscreen', className)}
      onMouseEnter={() => setPaused(true)}
      onMouseLeave={() => setPaused(false)}
      onFocusCapture={() => setPaused(true)}
      onBlurCapture={() => setPaused(false)}
      aria-hidden="true"
    >
      {urls.map((u, i) => (
        <img
          key={`${u}-${i}`}
          src={u}
          alt=""
          draggable={false}
          loading="lazy"
          decoding="async"
          className={cx('ce-set-rotator-slide', i === index ? 'is-active' : 'is-idle')}
        />
      ))}
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Catalog cards                                                      */
/* ------------------------------------------------------------------ */

export interface EntityCardProps {
  entity: EntityRecord;
  onOpen?: (id: string) => void;
  onSelect?: (id: string) => void;
  selected?: boolean;
  compact?: boolean;
  /** Detail panel for Epiphany hover/focus/touch is managed by the parent. */
  epiphanyRevealed?: boolean;
  onToggleEpiphany?: (id: string | null) => void;
  onOpenSet?: (id: string) => void;
  pieceArtwork?: Record<string, string | null>;
}

export function EntityCard({
  entity,
  onOpen,
  onSelect,
  selected,
  compact,
  epiphanyRevealed,
  onToggleEpiphany,
  onOpenSet,
  pieceArtwork,
}: EntityCardProps) {
  const name = entityName(entity);
  const kind = entity.kind ?? 'item';
  const art = primaryArtwork(entity);
  const tone = rarityTone(toNum(entity.rarity));
  const gv = grantableVariants(entity);
  const summaryRaw = cleanText(entity.summary);
  const summary = summaryRaw.toLowerCase() === name.toLowerCase() ? '' : summaryRaw;
  const subRaw = entitySubtitle(entity);
  const sub = subRaw.toLowerCase() === name.toLowerCase() ? '' : subRaw;
  const isEpiphany = kind === 'epiphany';
  const isSet = kind === 'implement_set';
  const repRanked = [...grantableVariants(entity)].sort((a, b) => {
    const rr = (toNum(b.rarity) ?? 0) - (toNum(a.rarity) ?? 0);
    return rr !== 0 ? rr : (toNum(b.equipment_level) ?? 0) - (toNum(a.equipment_level) ?? 0);
  });
  const rep = repRanked.find((v) => cleanText(v.description_resolved)) ?? repRanked[0] ?? entity.variants?.[0] ?? null;
  const stats = useMemo(() => (rep ? humanStats(rep).slice(0, 4) : []), [rep]);
  const repEffect = variantEffectInfo(entity, rep);
  const setEffect = isSet ? setEffectInfo(entity) : null;
  const setUrls = isSet ? memberArtworkUrls(entity, pieceArtwork) : [];
  const extraCount = gv.length > 1 ? gv.length - 1 : 0;

  const open = () => {
    if (onSelect) onSelect(entity.id);
    else onOpen?.(entity.id);
  };

  return (
    <article
      className={cx(
        'gw-card',
        'ce-card',
        `ce-${kind}`,
        `rarity-${tone}`,
        kind === 'character' && 'is-portrait',
        isSet && 'is-set',
        selected && 'is-selected',
        compact && 'is-compact',
      )}
      onMouseEnter={isEpiphany && onToggleEpiphany ? () => onToggleEpiphany(entity.id) : undefined}
      onMouseLeave={isEpiphany && onToggleEpiphany ? () => onToggleEpiphany(null) : undefined}
    >
      <div className="gw-card-art ce-art">
        <button type="button" className="gw-card-art-btn" onClick={open} aria-label={`${onSelect ? 'Select' : 'Open'} ${name}`}>
          {isSet ? (
            <RotatingSetArt entity={entity} urls={setUrls} compact={compact} className="gw-card-icon" />
          ) : (
            <EntityArt
              url={art.url}
              name={name}
              rarity={entity.rarity}
              portrait={kind === 'character'}
              className="gw-card-icon"
            />
          )}
        </button>

        <span className={cx('gw-card-rarity', 'ce-rarity', `rarity-${tone}`)}>
          <span className="rarity-diamond" aria-hidden="true" />
          {isSet ? rarityRangeText(entity) : gv.length > 1 || (entity.rarity_range?.length ?? 0) > 1 ? rarityRangeText(entity) : rarityLabel(toNum(rep?.rarity ?? entity.rarity))}
        </span>

        {isEpiphany && onToggleEpiphany ? (
          <button
            type="button"
            className="ce-info-btn"
            onClick={(e) => {
              e.stopPropagation();
              onToggleEpiphany(epiphanyRevealed ? null : entity.id);
            }}
            aria-label={epiphanyRevealed ? `Hide ${name} effect details` : `Show ${name} effect details`}
            aria-expanded={Boolean(epiphanyRevealed)}
            title="Show effect and stats"
          >
            <Icon name="info" size={14} />
            <span className="sr-only">Effect</span>
          </button>
        ) : null}

        {isEpiphany && onToggleEpiphany ? (
          <div className={cx('eph-overlay', epiphanyRevealed && 'is-visible')} role="group" aria-label={`${name} effect details`}>
            <div className="eph-overlay-scroll">
              <div className="eph-overlay-head">
                <span className="eph-overlay-kicker">Epiphany · {rarityRangeText(entity)}</span>
                <strong>{name}</strong>
              </div>
              <div className="eph-overlay-block">
                <span className="eph-overlay-label">{repEffect.label}</span>
                {repEffect.text ? (
                  <p>{repEffect.text}</p>
                ) : (
                  <p className="eph-unresolved">{repEffect.note || 'No authored effect text is available for this variant.'}</p>
                )}
              </div>
              {stats.length > 0 ? (
                <div className="eph-overlay-block">
                  <span className="eph-overlay-label">Main &amp; secondary stats</span>
                  <ul className="eph-stat-list">
                    {stats.map((s) => (
                      <li key={s.key}>
                        <span>{s.label}</span>
                        <strong>{s.percent ? s.display : `+${s.display}`}</strong>
                      </li>
                    ))}
                  </ul>
                </div>
              ) : null}
              {rep ? (
                <span className="eph-overlay-note">
                  Preview uses Rarity {rep.rarity ?? '—'}
                  {rep.equipment_level !== null && rep.equipment_level !== undefined ? ` · Lv ${rep.equipment_level}` : ''}
                </span>
              ) : null}
            </div>
          </div>
        ) : null}
      </div>

      <div className="gw-card-info ce-info">
        {onSelect ? (
          <button type="button" className="gw-card-name ce-name" onClick={open} title={name}>
            {name}
          </button>
        ) : (
          <button type="button" className="gw-card-name ce-name" onClick={open} title={name}>
            {name}
          </button>
        )}

        {kind === 'character' ? (
          <div className="ce-meta">
            <span className="ce-meta-line">{entity.rarity !== null && entity.rarity !== undefined ? rarityLabel(toNum(entity.rarity)) : 'Unranked'}</span>
          </div>
        ) : isEpiphany ? (
          <>
            {summary ? <p className="ce-summary">{summary}</p> : null}
            <div className="ce-meta">
              <span className="ce-meta-line">{extraCount > 0 ? `${gv.length} variants` : 'Single variant'}</span>
            </div>
          </>
        ) : isSet ? (
          <>
            <p className="ce-summary">
              {setEffect?.text ? setEffect.text : setEffect?.unresolved ? 'Set bonus values unresolved — see details.' : 'No authored set effect summary.'}
            </p>
            <div className="ce-meta">
              <span className="ce-meta-line">{(entity.pieces ?? []).length} pieces</span>
              <button
                type="button"
                className="ce-set-link"
                onClick={(e) => {
                  e.stopPropagation();
                  onOpenSet?.(entity.id);
                }}
              >
                Inspect set <Icon name="arrowRight" size={11} />
              </button>
            </div>
          </>
        ) : kind === 'implement_piece' ? (
          <>
            <div className="ce-meta">
              <span className="ce-meta-line">{sub || 'Equipment'}</span>
            </div>
            <div className="ce-meta">
              {extraCount > 0 ? <span className="ce-variant-count">{gv.length} variants</span> : null}
              {entity.set_id ? (
                <button
                  type="button"
                  className="ce-set-link"
                  onClick={(e) => {
                    e.stopPropagation();
                    const setEntityId = `implement-set:${entity.set_id}`;
                    onOpenSet?.(setEntityId);
                  }}
                  title={`Open ${entity.set_name || 'equipment set'}`}
                >
                  View set <Icon name="arrowRight" size={11} />
                </button>
              ) : null}
            </div>
          </>
        ) : (
          <>
            {summary && kind !== 'implement_set' ? <p className="ce-summary">{summary}</p> : null}
            <div className="ce-meta">
              <span className="ce-meta-line">{sub || 'Item'}</span>
              {extraCount > 0 ? <span className="ce-variant-count">{gv.length} variants</span> : null}
            </div>
          </>
        )}
      </div>
      {onSelect && selected ? (
        <span className="ce-selected-mark" aria-hidden="true">
          <Icon name="check" size={12} strokeWidth={2.4} />
        </span>
      ) : null}
    </article>
  );
}

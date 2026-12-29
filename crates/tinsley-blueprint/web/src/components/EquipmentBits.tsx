import { Fragment } from 'react';
import type { Id, ResolvedEquipment } from '../types';
import { ItemIcon, rarityLabel } from './CatalogBits';
import { cx, text } from '../format';

/** Empty motive/equipment references are persisted as 0 or null. */
export function equipmentReferenceIsEmpty(rawId: string | number | null | undefined): boolean {
  const s = text(rawId).trim();
  return s === '' || s === '0';
}

export function equipmentStatusLabel(
  reference: ResolvedEquipment | null | undefined,
  rawId?: string | number | null,
  kind: string | null = 'equipment',
): string {
  if (reference?.status === 'not_equipped') return 'Not equipped';
  if (!reference) {
    return equipmentReferenceIsEmpty(rawId) ? 'Not equipped' : `Unresolved ${kind || 'equipment'} #${text(rawId)}`;
  }
  if (!reference.resolved) {
    return reference.uniq_id
      ? `Unresolved ${reference.kind || kind || 'equipment'} #${reference.uniq_id}`
      : 'Not equipped';
  }
  return reference.name || `Item #${text(reference.item_id ?? '')}`;
}

function EquipmentIcon({ reference }: { reference: ResolvedEquipment }) {
  return (
    <ItemIcon
      item={{
        id: (reference.item_id ?? reference.uniq_id ?? '') as Id,
        name: reference.name,
        category: reference.kind === 'motive' ? 'motives' : 'equipment',
        rarity: reference.rarity,
        icon_url: reference.icon_url,
      }}
      size="xs"
      className="roster-equip-icon"
    />
  );
}

function VerifiedBadge({ reference }: { reference: ResolvedEquipment }) {
  return (
    <span
      className={cx('roster-equip-badge', reference.verified ? 'is-verified' : 'is-unverified')}
      title={
        reference.verified
          ? `Metadata verified against ${reference.source || 'the local catalog'}`
          : 'Catalog metadata could not be verified'
      }
    >
      {reference.verified ? 'Verified' : 'Unverified'}
    </span>
  );
}

/** Single motive/equipment reference rendered inside the roster facts grid. */
export function EquipmentReference({
  label,
  reference,
  rawId,
  kind = 'equipment',
}: {
  label: string;
  reference?: ResolvedEquipment | null;
  rawId?: string | number | null;
  kind?: string | null;
}) {
  const equipped = Boolean(reference && reference.status !== 'not_equipped' && reference.resolved);
  const empty = reference?.status === 'not_equipped' || (!reference && equipmentReferenceIsEmpty(rawId));
  return (
    <span className="roster-equip">
      <span className="mini-label">{label}</span>
      {equipped && reference ? (
        <span className="roster-equip-line">
          <EquipmentIcon reference={reference} />
          <span className="roster-equip-name" title={reference.name ?? undefined}>
            {reference.name || `Item #${text(reference.item_id)}`}
          </span>
          {reference.level !== null ? <span className="roster-equip-meta mono">Lv {reference.level}</span> : null}
          {reference.rarity !== null ? <span className="roster-equip-meta">{rarityLabel(reference.rarity)}</span> : null}
          <VerifiedBadge reference={reference} />
        </span>
      ) : (
        <span className="roster-equip-empty">
          {empty ? 'Not equipped' : equipmentStatusLabel(reference, rawId, kind)}
        </span>
      )}
    </span>
  );
}

/** Equipment unique items owned by a character (non-motive gear). */
export function CharacterEquipmentList({ equipment }: { equipment?: ResolvedEquipment[] | null }) {
  const list = equipment ?? [];
  if (list.length === 0) return null;
  return (
    <div className="roster-equipment" aria-label="Equipped gear">
      <span className="mini-label">Equipment</span>
      <div className="roster-equipment-list">
        {list.map((eq, i) => (
          <span
            className="roster-equip-chip"
            key={`${eq.uniq_id ?? eq.item_id ?? 'eq'}-${i}`}
            title={eq.uniq_id ? `Instance ${eq.uniq_id} · Item ${text(eq.item_id)}` : undefined}
          >
            {eq.resolved ? <EquipmentIcon reference={eq} /> : null}
            <span className="roster-equip-chip-name">
              {eq.resolved ? (eq.name || `Item #${text(eq.item_id)}`) : `Unresolved equipment #${text(eq.uniq_id)}`}
            </span>
            {eq.level !== null ? <span className="mono roster-equip-meta">Lv {eq.level}</span> : null}
            {eq.rarity !== null ? <span className="roster-equip-meta">{rarityLabel(eq.rarity)}</span> : null}
            {eq.resolved ? <VerifiedBadge reference={eq} /> : null}
          </span>
        ))}
      </div>
    </div>
  );
}

/** Raw opaque identifiers kept in a collapsed technical disclosure. */
export function CharacterTechnicalDetails({
  instId,
  characterId,
  motiveUniqId,
  motive,
  equipment,
}: {
  instId: string;
  characterId: string;
  motiveUniqId: string | null;
  motive?: ResolvedEquipment | null;
  equipment?: ResolvedEquipment[] | null;
}) {
  const gear = equipment ?? [];
  return (
    <details className="roster-tech">
      <summary>Technical IDs</summary>
      <dl className="roster-tech-grid">
        <dt>Instance ID</dt>
        <dd className="mono">{text(instId) || '—'}</dd>
        <dt>Character ID</dt>
        <dd className="mono">{text(characterId) || '—'}</dd>
        <dt>Motive uniq ID</dt>
        <dd className="mono">{motiveUniqId !== null && text(motiveUniqId) !== '' ? text(motiveUniqId) : '—'}</dd>
        {motive?.uniq_id ? (
          <>
            <dt>Motive instance ID</dt>
            <dd className="mono">{motive.uniq_id}</dd>
          </>
        ) : null}
        {motive?.item_id ? (
          <>
            <dt>Motive item ID</dt>
            <dd className="mono">{motive.item_id}</dd>
          </>
        ) : null}
        {gear.map((eq, i) => (
          <Fragment key={`${eq.uniq_id ?? 'eq'}-${i}`}>
            <dt>{`Equipment ${i + 1} uniq ID`}</dt>
            <dd className="mono">{eq.uniq_id ?? '—'}</dd>
            <dt>{`Equipment ${i + 1} item ID`}</dt>
            <dd className="mono">{eq.item_id ?? '—'}</dd>
          </Fragment>
        ))}
      </dl>
    </details>
  );
}

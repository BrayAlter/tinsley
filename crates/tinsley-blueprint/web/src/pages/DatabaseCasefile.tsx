import { useEffect, useMemo, useRef, useState } from 'react';
import { api, toApiError } from '../api';
import { useAsync } from '../hooks';
import { normalizePlayerDetail, normalizeTeam } from '../normalize';
import { fallbackItemLabel, itemKey } from '../names';
import type {
  DbAccountDetail,
  DbDossier,
  DbMailClaim,
  DbOnlineSession,
  DbSnapshotMetadata,
  DbWelcomeDelivery,
  Id,
} from '../types';
import { routeHref, encodePath } from '../router';
import { isAdminRole, isStaffRole, useCapability, useSession } from '../session';
import { cx, fmtDateTime, fmtNumber, fmtRelative, initials, text } from '../format';
import { Icon } from '../components/Icons';
import { BrandEmblem } from '../components/Brand';
import { ItemIcon, rarityLabel, rarityTone } from '../components/CatalogBits';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { Modal } from '../components/Modal';
import { DataValue } from '../components/DataValue';
import { CharacterEquipmentList, CharacterTechnicalDetails, EquipmentReference } from '../components/EquipmentBits';
import { useToast } from '../components/Toast';
import {
  CopyButton,
  EmptyState,
  ErrorState,
  Field,
  InlineAlert,
  Pill,
  Segmented,
  SkeletonRows,
} from '../components/ui';
import {
  DOSSIER_TABS,
  Section,
  Vital,
  gemLabel,
  useCatalogItems,
} from '../components/CasefileBits';
import type { DossierTab } from '../components/CasefileBits';

type StatusTone = 'ok' | 'warn' | 'danger' | 'info' | 'muted' | 'gold' | 'violet';
type AccountClass = 'player' | 'tester' | 'synthetic' | 'unknown';

const CLASS_LABEL: Record<AccountClass, string> = {
  player: 'Player',
  tester: 'Tester',
  synthetic: 'Synthetic',
  unknown: 'Unclassified',
};

const CLASS_MEANING: Record<AccountClass, string> = {
  player: 'No automated-test naming marker; treated as a regular player account (heuristic).',
  tester: 'Account name is tester or tester followed only by digits (heuristic).',
  synthetic: 'Account name matches an automated-test or probe naming pattern (heuristic).',
  unknown: 'Ambiguous account name that could not be confidently classified (heuristic).',
};

function isAccountClass(value: unknown): value is AccountClass {
  return value === 'player' || value === 'tester' || value === 'synthetic' || value === 'unknown';
}

function statusTone(status: string): StatusTone {
  switch (status) {
    case 'active':
      return 'ok';
    case 'invited':
      return 'info';
    case 'suspended':
      return 'warn';
    case 'disabled':
    case 'deleted':
      return 'danger';
    default:
      return 'muted';
  }
}

/**
 * The DB dossier already returns the gameplay fields the Phase II casefile
 * consumes (level, map, characters, inventory, quests, team, wallet). These
 * optional labels are present on the wire but were not declared on DbDossier.
 */
interface DbDossierRaw extends Omit<DbDossier, 'team_exp' | 'world_level'> {
  uid?: Id | null;
  level_label?: string | null;
  world_level?: number | null;
  world_level_label?: string | null;
  team_exp?: number | null;
  team_exp_label?: string | null;
  stamina?: number | null;
  stamina_label?: string | null;
  map_kind?: string | null;
  map_kind_label?: string | null;
  location?: { kind_label?: string | null; name?: string | null; display_name?: string | null } | null;
  active_task_name?: string | null;
  current_task_name?: string | null;
  current_task_status?: string | null;
  account_class?: string | null;
  account_class_basis?: string | null;
  account_class_confidence?: string | null;
  account_class_authoritative?: boolean | null;
}

/**
 * Database team rows store members with `char_id` and legacy-shaped gem
 * arrays `[[slot, item_id, state]]`. Adapt them to the shared team shape so
 * the accepted team cards and gem labels keep working without inventing data.
 */
function normalizeDbTeam(raw: unknown): ReturnType<typeof normalizeTeam> {
  if (!raw || typeof raw !== 'object') return [];
  const r = raw as Record<string, unknown>;
  // The dossier exposes both a legacy array form (`team.members`) and the
  // structured `team.members_detail` rows; structured rows win when present.
  const structured = Array.isArray(r.members_detail) ? r.members_detail : null;
  const membersRaw = structured ?? (Array.isArray(r.members) ? r.members : []);
  const members = membersRaw.map((m) => {
    let inst: unknown = '—';
    let char: unknown = '—';
    let gemsRaw: unknown[] = [];
    if (Array.isArray(m)) {
      inst = m[0] ?? '—';
      char = m[1] ?? '—';
      gemsRaw = Array.isArray(m[2]) ? m[2] : [];
    } else if (m && typeof m === 'object') {
      const mr = m as Record<string, unknown>;
      inst = mr.inst_id ?? '—';
      char = mr.character_id ?? mr.char_id ?? '—';
      gemsRaw = Array.isArray(mr.gems) ? mr.gems : [];
    }
    const gems = gemsRaw.map((g) => {
      if (Array.isArray(g)) return { slot: g[0] ?? '—', item_id: g[1] ?? '—', state: g[2] ?? null };
      const gr = (g && typeof g === 'object' ? g : {}) as Record<string, unknown>;
      return { slot: gr.slot ?? '—', item_id: gr.item_id ?? '—', state: gr.state ?? null };
    });
    return {
      inst_id: inst,
      character_id: char,
      name: null,
      gems,
    };
  });
  return normalizeTeam({ slot: r.slot ?? 1, members });
}

type DetailAction = 'suspend' | 'restore' | 'disable' | 'delete';

export function DatabaseAccountDetail({ id }: { id: string }) {
  const { user } = useSession();
  const admin = isAdminRole(user.role);
  const staff = isStaffRole(user.role);
  const { feature: statusFeature } = useCapability('account_status_management');
  const canMutateBase = admin && statusFeature?.status === 'implemented';
  const toast = useToast();

  const state = useAsync<{ detail: DbAccountDetail; dossier: DbDossierRaw }>(async (signal) => {
    const [detail, dossier] = await Promise.all([
      api<DbAccountDetail>(`/api/accounts/${encodePath(id)}`, { signal }),
      api<DbDossierRaw>(`/api/players/${encodePath(id)}`, { signal }),
    ]);
    return { detail, dossier };
  }, [id]);

  const [tab, setTab] = useState<DossierTab>('overview');
  const [invQuery, setInvQuery] = useState('');
  const [invView, setInvView] = useState<'grid' | 'list'>('grid');
  const tabRefs = useRef<Record<string, HTMLButtonElement | null>>({});

  const [actionDialog, setActionDialog] = useState<DetailAction | null>(null);
  const [revokeOpen, setRevokeOpen] = useState(false);
  const [resetOpen, setResetOpen] = useState(false);
  const [secretResult, setSecretResult] = useState<{ title: string; label: string; value: string; note: string } | null>(null);
  const [reason, setReason] = useState('');
  const [resetExpires, setResetExpires] = useState('600');
  const [resetMustChange, setResetMustChange] = useState(true);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);

  useEffect(() => {
    setTab('overview');
    setInvQuery('');
    setActionDialog(null);
    setRevokeOpen(false);
    setResetOpen(false);
    setReason('');
    setActionError(null);
  }, [id]);

  const detail = state.data?.detail ?? null;
  const rawDossier = state.data?.dossier ?? null;
  const player = useMemo(() => (rawDossier ? normalizePlayerDetail(rawDossier) : null), [rawDossier]);

  const inventory = useMemo(() => player?.inventory ?? [], [player]);
  const characters = useMemo(() => player?.characters ?? [], [player]);
  const roster = useMemo(() => player?.roster ?? [], [player]);
  const team = useMemo(() => normalizeDbTeam(rawDossier?.team ?? player?.team), [rawDossier, player]);
  const reactorGems = useMemo(() => player?.reactor?.gems ?? [], [player]);

  const flatMembers = useMemo(
    () => team.flatMap((slot) => slot.members.map((m) => ({ ...m, slot: slot.slot }))),
    [team],
  );

  const gemItemIds = useMemo<Id[]>(() => {
    const ids: Id[] = [];
    for (const m of flatMembers) for (const g of m.gems) ids.push(g.item_id);
    for (const g of reactorGems) ids.push(g.item_id);
    return ids;
  }, [flatMembers, reactorGems]);

  const characterIds = useMemo<Id[]>(() => {
    const ids: Id[] = [];
    for (const c of characters) ids.push(c.character_id);
    for (const r of roster) ids.push(r);
    for (const m of flatMembers) ids.push(m.character_id);
    return ids;
  }, [characters, roster, flatMembers]);

  const allItemIds = useMemo<Id[]>(
    () => [...inventory.map((i) => i.item_id), ...gemItemIds, ...characterIds],
    [inventory, gemItemIds, characterIds],
  );
  const catalog = useCatalogItems(allItemIds);

  const runStatus = async (action: DetailAction, confirm: string) => {
    if (!detail) return;
    setBusy(true);
    setActionError(null);
    try {
      await api(`/api/accounts/${encodePath(detail.account_id)}/status`, {
        method: 'POST',
        body: { action, confirm, reason: reason.trim() || undefined },
      });
      setBusy(false);
      setActionDialog(null);
      setReason('');
      toast.push(`Account status action “${action}” was accepted by the server account API.`, 'ok', 'Account updated');
      state.reload(true);
    } catch (err) {
      setActionError(toApiError(err).message);
      setBusy(false);
    }
  };

  const runRevoke = async () => {
    if (!detail) return;
    setBusy(true);
    setActionError(null);
    try {
      await api(`/api/accounts/${encodePath(detail.account_id)}/sessions/revoke`, {
        method: 'POST',
        body: { confirm: 'REVOKE SESSIONS' },
      });
      setBusy(false);
      setRevokeOpen(false);
      toast.push('Active sessions were revoked by the server account API.', 'ok', 'Sessions revoked');
      state.reload(true);
    } catch (err) {
      setActionError(toApiError(err).message);
      setBusy(false);
    }
  };

  const runReset = async () => {
    if (!detail) return;
    setBusy(true);
    setActionError(null);
    try {
      const expires = Number(resetExpires);
      const body: Record<string, unknown> = {
        confirm: 'RESET CREDENTIAL',
        must_change: resetMustChange,
      };
      if (Number.isFinite(expires) && expires > 0) body.expires_in_seconds = Math.floor(expires);
      const resp = await api<{ result?: Record<string, unknown> }>(`/api/accounts/${encodePath(detail.account_id)}/credential-reset`, {
        method: 'POST',
        body,
      });
      setBusy(false);
      setResetOpen(false);
      const result = resp.result ?? {};
      const ticket = typeof result.ticket === 'string' ? result.ticket : '';
      setSecretResult({
        title: 'Enrollment ticket shown once',
        label: 'one-time enrollment ticket',
        value: ticket,
        note: `Ticket ID ${text(result.ticket_id)} · sessions revoked ${text(result.sessions_revoked ?? 0)}. Copy this ticket now — it is never logged, audited or shown again.`,
      });
      state.reload(true);
    } catch (err) {
      setActionError(toApiError(err).message);
      setBusy(false);
    }
  };

  if (state.loading && !state.data) {
    return (
      <div className="players-page players-dossier-page">
        <header className="dossier-head dossier-head-loading">
          <div className="dossier-head-main">
            <a className="dossier-back" href={routeHref('players')}>
              <Icon name="arrowLeft" size={14} /> All players
            </a>
            <h1 className="dossier-title dossier-title-inline">Loading account…</h1>
          </div>
        </header>
        <div className="card">
          <SkeletonRows rows={10} />
        </div>
      </div>
    );
  }

  if (!detail || !player || !rawDossier) {
    return (
      <div className="players-page players-dossier-page">
        <header className="dossier-head dossier-head-loading">
          <div className="dossier-head-main">
            <a className="dossier-back" href={routeHref('players')}>
              <Icon name="arrowLeft" size={14} /> All players
            </a>
            <h1 className="dossier-title dossier-title-inline">{id}</h1>
          </div>
        </header>
        {state.error?.status === 404 ? (
          <div className="card">
            <EmptyState
              icon="user"
              title="Account not found"
              hint="No account matched this UUID or display name in the registered account directory."
              action={
                <a className="btn btn-primary" href={routeHref('players')}>
                  Back to players
                </a>
              }
            />
          </div>
        ) : (
          <ErrorState error={state.error} onRetry={() => state.reload(false)} title={`Could not load ${id}`} />
        )}
      </div>
    );
  }

  const mail = rawDossier.mail;
  const gameplay = rawDossier.gameplay;
  const snapshots = rawDossier.account_snapshots;
  const snapshotItems: DbSnapshotMetadata[] = snapshots?.items ?? [];
  const sessions: DbOnlineSession[] = detail.online_sessions_detail ?? [];
  const auditRows = detail.recent_admin_audit ?? [];
  const adminMails = mail?.admin_mails ?? [];
  const claims: DbMailClaim[] = mail?.claims ?? [];
  const welcome: DbWelcomeDelivery[] = mail?.welcome_deliveries ?? [];
  const claimedIds = mail?.claimed_ids ?? [];
  const deletedIds = mail?.deleted_ids ?? [];
  const persistence = rawDossier.persistence ?? {};
  const readViews = Array.isArray(persistence.read_views) ? persistence.read_views.map((v) => text(v)).filter(Boolean) : [];

  const displayName = player.account || detail.account || id;
  const accountId = detail.account_id || id;
  const protectedAccount = Boolean(detail.protected);
  const canMutate = canMutateBase && !protectedAccount;
  const actionDisabledNote = protectedAccount
    ? detail.mutation_gate ||
      'This account is protected: Blueprint refuses status, session and credential mutations before calling the server account API.'
    : 'Account changes are unavailable without a configured server account API URL and scoped service token.';
  const quests = player.quests;
  const wallet = player.wallet ?? [];
  const primaryActive = quests?.primary_active ?? null;
  const mainQuest = quests?.main ?? null;
  const mainQuestName =
    mainQuest?.display_name ||
    mainQuest?.name ||
    (mainQuest ? `Quest #${text(mainQuest.task_id)}` : null);
  const activeQuestName = primaryActive?.display_name || primaryActive?.name || player.active_task_name || null;
  const mainStatus = mainQuest?.status || player.current_task_status || null;
  const mainStatusLabel = mainStatus === 'completed' ? 'Completed' : mainStatus === 'active' ? 'In progress' : null;

  const hasMapId = player.map_id !== null && player.map_id !== undefined && text(player.map_id) !== '' && text(player.map_id) !== '0';
  const mapDisplay =
    player.map_name ||
    player.map_label ||
    (hasMapId ? `Location #${text(player.map_id)}` : '—');
  const mapKindLabel = player.map_kind_label || player.location?.kind_label || null;
  const locationIsText = Boolean(player.map_name || player.map_label);
  const levelLabel = player.level_label || 'Reputation Level';
  const worldLevelLabel = player.world_level_label || 'World Level';
  const teamExpLabel = player.team_exp_label || 'Reputation EXP';
  const staminaLabel = player.stamina_label || 'Vitality';

  const rawClass = detail.account_class ?? player.account_class;
  const detailClass = isAccountClass(rawClass) ? rawClass : null;
  const classBasis = detail.account_class_basis || player.account_class_basis || null;

  const teamLeader = flatMembers[0] ?? null;
  const validId = (v: Id | null | undefined): v is Id => v !== null && v !== undefined && text(v) !== '' && text(v) !== '—';
  const candidatePrimary: Id | null = [teamLeader?.character_id, roster[0] ?? null, characters[0]?.character_id ?? null].find(validId) ?? null;
  const primaryCharId: Id | null = candidatePrimary;
  const primaryChar = primaryCharId !== null ? catalog[itemKey(primaryCharId)] ?? null : null;
  const primaryCharRecord =
    primaryCharId !== null ? characters.find((c) => text(c.character_id) === text(primaryCharId)) ?? null : null;
  const primaryCharName =
    primaryCharRecord?.name ||
    teamLeader?.name ||
    primaryChar?.name ||
    (primaryCharId !== null ? `Character ${text(primaryCharId)}` : null);
  const primaryCharIconUrl = primaryCharRecord?.icon_url || primaryChar?.icon_url || null;

  const rosterSet = new Set(roster.map((r) => text(r)));
  const teamByChar = new Map<string, { slot: Id; leader: boolean }>();
  flatMembers.forEach((m, idx) => {
    const key = text(m.character_id);
    if (key && !teamByChar.has(key)) teamByChar.set(key, { slot: m.slot, leader: idx === 0 });
  });
  const charById = new Map(characters.map((c) => [text(c.character_id), c]));

  const inventoryTotal = inventory.reduce((sum, i) => sum + (i.count || 0), 0);
  const bagRows = inventory.map((inv, i) => {
    const info = catalog[itemKey(inv.item_id)] ?? null;
    const label = inv.name || info?.name || fallbackItemLabel(inv.item_id);
    const category = inv.category || info?.category || null;
    const rarity = inv.rarity ?? info?.rarity ?? null;
    return { inv, i, label, category, rarity, icon_url: inv.icon_url || info?.icon_url || null };
  });
  const invFilter = invQuery.trim().toLowerCase();
  const filteredBag = invFilter
    ? bagRows.filter(
        ({ label, category, inv }) =>
          label.toLowerCase().includes(invFilter) ||
          (category ?? '').toLowerCase().includes(invFilter) ||
          text(inv.item_id).toLowerCase().includes(invFilter),
      )
    : bagRows;

  const tabs = DOSSIER_TABS.map((t) => {
    if (t.id === 'roster') return { ...t, countLabel: `${fmtNumber(characters.length, true)} owned` };
    if (t.id === 'inventory') return { ...t, countLabel: `${fmtNumber(inventory.length, true)} stacks` };
    if (t.id === 'mail') return { ...t, countLabel: `${fmtNumber(quests?.completed_count ?? 0, true)} done` };
    return t;
  });

  const actionMeta: Record<DetailAction, { title: string; description: string; tone: 'danger' | 'default'; label: string }> = {
    suspend: { title: 'Suspend account', description: 'Suspends sign-in and gameplay for this account through the server account API.', tone: 'danger', label: 'Suspend account' },
    restore: { title: 'Restore account', description: 'Restores an invited, suspended or disabled account to active status through the server account API.', tone: 'default', label: 'Restore account' },
    disable: { title: 'Disable account', description: 'Disables this account through the server account API until an operator restores it.', tone: 'danger', label: 'Disable account' },
    delete: { title: 'Delete account', description: 'Marks the account deleted through the server account API. This is a destructive moderation action.', tone: 'danger', label: 'Delete account' },
  };

  return (
    <div className="players-page players-dossier-page">
      <header className="dossier-head">
        <div className="dossier-head-main">
          <a className="dossier-back" href={routeHref('players')}>
            <Icon name="arrowLeft" size={14} /> All players
          </a>
          <div className="dossier-crumb">
            <span className="dossier-crumb-label">Account casefile</span>
            <span className="dossier-crumb-rule" aria-hidden="true" />
            <span className="dossier-crumb-meta">
              UID <span className="mono">{player.uid !== null ? text(player.uid) : '—'}</span>
            </span>
            <span className="dossier-crumb-meta">Database mode</span>
            {state.loadedAt ? <span className="dossier-crumb-meta">Loaded {fmtRelative(state.loadedAt)}</span> : null}
          </div>
        </div>
        <div className="dossier-head-actions">
          <button type="button" className="btn btn-sm btn-ghost" onClick={() => state.reload(true)} disabled={state.loading}>
            <Icon name="refresh" size={15} />
            {state.loading ? 'Refreshing…' : 'Refresh'}
          </button>
          <a className="btn btn-sm" href={routeHref(`quests?account=${encodeURIComponent(displayName)}`)}>
            <Icon name="map" size={15} />
            Inspect quest
          </a>
          {staff ? (
            <a className="btn btn-sm btn-primary" href={routeHref(`sparrow?to=${encodeURIComponent(displayName)}`)}>
              <Icon name="send" size={15} />
              Send via Sparrow Post
            </a>
          ) : null}
        </div>
      </header>

      {state.error ? (
        <div className="stack-sm">
          <InlineAlert tone="warn" compact>
            Refresh failed — showing the last successful casefile: {state.error.message}
          </InlineAlert>
        </div>
      ) : null}

      <section className="dossier-file" aria-label="Account summary">
        <div className="dossier-file-main">
          <div className={cx('dossier-portrait', `rarity-${rarityTone(primaryChar?.rarity ?? null)}`, primaryCharId === null && 'is-fallback')}>
            {primaryCharId !== null ? (
              <>
                <ItemIcon
                  item={{
                    id: primaryCharId,
                    name: primaryCharName,
                    category: 'characters',
                    rarity: primaryChar?.rarity ?? null,
                    icon_url: primaryCharIconUrl,
                  }}
                  size="xl"
                  portrait
                  className="dossier-portrait-icon"
                />
                {primaryCharName ? (
                  <span className="dossier-portrait-caption" title={`Active team leader portrait: ${primaryCharName}`}>
                    <span className="dossier-portrait-role">Active team leader</span>
                    <span className="dossier-portrait-name">{primaryCharName}</span>
                  </span>
                ) : null}
              </>
            ) : (
              <>
                <span className="dossier-emblem" aria-hidden="true">
                  <BrandEmblem size={52} />
                  <span className="dossier-emblem-initials">{initials(displayName)}</span>
                </span>
                <span className="dossier-portrait-caption" title="No character portrait available — account emblem shown">
                  <span className="dossier-portrait-role">No character</span>
                  <span className="dossier-portrait-name">{displayName}</span>
                </span>
              </>
            )}
          </div>

          <div className="dossier-identity">
            <div className="dossier-title-row">
              <h1 className="dossier-title">{displayName}</h1>
              <div className="pill-row">
                <Pill tone={player.online ? 'ok' : 'muted'} dot>
                  {player.online ? 'Online' : 'Offline'}
                </Pill>
                <Pill tone={statusTone(detail.status)} dot title="Account status reported by the server">
                  {detail.status || 'unknown'}
                </Pill>
                {protectedAccount ? (
                  <Pill tone="muted" icon="lock" title={detail.mutation_gate || 'Protected accounts cannot be modified by Blueprint'}>
                    Protected
                  </Pill>
                ) : null}
              </div>
            </div>

            <div className="dossier-idrow">
              <div className="dossier-idcell">
                <span className="mini-label">Active team leader</span>
                <span className="dossier-idvalue">{primaryCharName ?? 'No character recorded'}</span>
              </div>
              <div className="dossier-idcell">
                <span className="mini-label">Character ID</span>
                <span className="dossier-idvalue mono">{primaryCharId !== null ? `#${text(primaryCharId)}` : '—'}</span>
              </div>
              <div className="dossier-idcell">
                <span className="mini-label">Account class</span>
                <span className="dossier-idvalue">
                  {detailClass ? (
                    <>
                      <span className={cx('pl-class', `pl-class-${detailClass}`)}>{CLASS_LABEL[detailClass]}</span>
                      <Pill tone="muted" title="Account classes are heuristic, not authoritative identity metadata">
                        Heuristic
                      </Pill>
                      <span className="dossier-basis">{classBasis || CLASS_MEANING[detailClass]}</span>
                    </>
                  ) : (
                    <span className="dv-empty">Not reported by the backend</span>
                  )}
                </span>
              </div>
            </div>

            {primaryActive ? (
              <div className="dossier-now">
                <span className="dossier-now-label">Active quest</span>
                <span className="dossier-now-value">{activeQuestName}</span>
                <span className="dossier-now-meta">
                  {primaryActive.category ? `${primaryActive.category} · ` : ''}
                  {primaryActive.objective || 'No authored objective text'}
                </span>
                <span className="dossier-now-meta mono">
                  T{text(primaryActive.task_id)}
                  {primaryActive.step_id !== null && primaryActive.step_id !== undefined ? ` / S${text(primaryActive.step_id)}` : ''}
                </span>
              </div>
            ) : mainQuest ? (
              <div className="dossier-now">
                <span className="dossier-now-label">Main story{mainStatusLabel ? ` · ${mainStatusLabel}` : ''}</span>
                <span className="dossier-now-value">{mainQuestName}</span>
                {mainQuest.objective ? <span className="dossier-now-meta">{mainQuest.objective}</span> : null}
                <span className="dossier-now-meta mono">
                  T{text(mainQuest.task_id)} / S{mainQuest.step_id !== null && mainQuest.step_id !== undefined ? text(mainQuest.step_id) : '—'}
                  {mainQuest.step_idx !== null && mainQuest.step_idx !== undefined ? ` · step ${fmtNumber(mainQuest.step_idx, true)}` : ''}
                </span>
              </div>
            ) : null}
          </div>
        </div>

        <div className="dossier-instruments">
          <Vital label={levelLabel} value={fmtNumber(player.level, true)} />
          <Vital
            label={worldLevelLabel}
            value={fmtNumber(player.world_level, true)}
            sub={player.world_level === null || player.world_level === undefined || Number(player.world_level) === 0 ? 'not reported' : undefined}
          />
          <Vital label={teamExpLabel} value={fmtNumber(player.team_exp, true)} />
          <Vital
            label={staminaLabel}
            value={fmtNumber(player.stamina, true)}
            sub={player.stamina === null || player.stamina === undefined ? 'not reported' : undefined}
          />
          <Vital
            label="Location"
            value={mapDisplay}
            mono={!locationIsText}
            text={locationIsText}
            sub={hasMapId ? `${mapKindLabel ? `${mapKindLabel} · ` : ''}#${text(player.map_id)}` : mapKindLabel || undefined}
          />
          <Vital label="Active roster" value={fmtNumber(roster.length, true)} />
          <Vital label="Completed tasks" value={fmtNumber(quests?.completed_count, true)} />
          <Vital label="Inventory stacks" value={fmtNumber(inventory.length, true)} />
        </div>
      </section>

      <nav className="dossier-tabs" role="tablist" aria-label="Casefile sections">
        {tabs.map((t) => (
          <button
            key={t.id}
            ref={(el) => {
              tabRefs.current[t.id] = el;
            }}
            type="button"
            role="tab"
            id={`db-dossier-tab-${t.id}`}
            aria-selected={tab === t.id}
            aria-controls={`db-dossier-panel-${t.id}`}
            tabIndex={tab === t.id ? 0 : -1}
            className={cx('dossier-tab', tab === t.id && 'is-active')}
            onClick={() => setTab(t.id)}
            onKeyDown={(e) => {
              if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft' && e.key !== 'Home' && e.key !== 'End') return;
              e.preventDefault();
              const idx = tabs.findIndex((x) => x.id === tab);
              let nextIdx = idx;
              if (e.key === 'ArrowRight') nextIdx = (idx + 1) % tabs.length;
              else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + tabs.length) % tabs.length;
              else if (e.key === 'Home') nextIdx = 0;
              else nextIdx = tabs.length - 1;
              const next = tabs[nextIdx];
              setTab(next.id);
              tabRefs.current[next.id]?.focus();
            }}
          >
            <Icon name={t.icon} size={15} />
            <span className="dossier-tab-label">{t.label}</span>
            {'countLabel' in t && t.countLabel ? <span className="dossier-tab-count">{t.countLabel}</span> : null}
          </button>
        ))}
      </nav>

      <div
        className="dossier-panel"
        role="tabpanel"
        id={`db-dossier-panel-${tab}`}
        aria-labelledby={`db-dossier-tab-${tab}`}
        tabIndex={0}
      >
        {/* ------------------------------ Overview ------------------------------ */}
        {tab === 'overview' ? (
          <div className="stack-lg">
            <div className="dossier-cols">
              <div className="dossier-col">
                <Section
                  title="Main story"
                  sub="The persisted main-story cursor is resolved through authored quest tables. Completed tasks are labelled Completed, never Active."
                  actions={
                    mainQuest ? (
                      <>
                        <Pill tone={mainStatus === 'completed' ? 'ok' : 'gold'} icon={mainStatus === 'completed' ? 'check' : 'activity'}>
                          {mainStatusLabel || 'Recorded'}
                        </Pill>
                        <Pill tone="muted" mono title="Internal task identifier">
                          Task {text(mainQuest.task_id)}
                        </Pill>
                      </>
                    ) : null
                  }
                >
                  {!quests ? (
                    <EmptyState compact icon="map" title="No quest state recorded" hint="No readable quest progress is stored for this account." />
                  ) : (
                    <div className="stack">
                      {mainQuest ? (
                        <>
                          <div className="quest-main-grid">
                            <div className="quest-main-cell">
                              <span className="mini-label">Quest</span>
                              <span className="quest-main-value">{mainQuestName}</span>
                            </div>
                            <div className="quest-main-cell">
                              <span className="mini-label">Status</span>
                              <span className="quest-main-value">{mainStatusLabel || 'Recorded'}</span>
                            </div>
                            <div className="quest-main-cell">
                              <span className="mini-label">Objective</span>
                              <span className="quest-main-value">
                                {mainQuest.objective || (mainQuest.objective_resolved === false ? 'No authored objective description' : '—')}
                              </span>
                            </div>
                            <div className="quest-main-cell">
                              <span className="mini-label">Step</span>
                              <span className="quest-main-value">
                                {mainQuest.step_idx !== null && mainQuest.step_idx !== undefined
                                  ? fmtNumber((mainQuest.step_idx ?? 0) + 1, true)
                                  : '—'}
                                <span className="muted-text small"> recorded index {fmtNumber(mainQuest.step_idx, true)}</span>
                              </span>
                            </div>
                          </div>
                          {mainQuest.category || mainQuest.area || mainQuest.set_name ? (
                            <div className="dossier-inline-links">
                              {mainQuest.category ? <Pill tone="muted">{mainQuest.category}</Pill> : null}
                              {mainQuest.area ? (
                                <Pill tone="muted" icon="map">
                                  {mainQuest.area}
                                </Pill>
                              ) : null}
                              {mainQuest.set_name ? <Pill tone="muted">{mainQuest.set_name}</Pill> : null}
                            </div>
                          ) : null}
                          {mainQuest.description ? <p className="muted-text quest-description">{mainQuest.description}</p> : null}
                          <details className="disclosure">
                            <summary>Technical quest identifiers</summary>
                            <dl className="kv kv-compact">
                              <div className="kv-row">
                                <dt>Task ID</dt>
                                <dd className="mono">{text(mainQuest.task_id)}</dd>
                              </div>
                              <div className="kv-row">
                                <dt>Step ID</dt>
                                <dd className="mono">{mainQuest.step_id !== null && mainQuest.step_id !== undefined ? text(mainQuest.step_id) : '—'}</dd>
                              </div>
                              <div className="kv-row">
                                <dt>Step index</dt>
                                <dd className="mono">{fmtNumber(mainQuest.step_idx, true)}</dd>
                              </div>
                              <div className="kv-row">
                                <dt>Progress count</dt>
                                <dd className="mono">{fmtNumber(mainQuest.progress_count, true)}</dd>
                              </div>
                              <div className="kv-row">
                                <dt>Source table</dt>
                                <dd className="mono">{mainQuest.source || '—'}</dd>
                              </div>
                            </dl>
                          </details>
                        </>
                      ) : (
                        <p className="muted-text">No main-story cursor is recorded for this account.</p>
                      )}

                      <div>
                        <h3 className="dossier-sub-title">Active quests</h3>
                        {(quests.active_quests ?? []).length === 0 ? (
                          <p className="muted-text">No active quests are recorded for this account.</p>
                        ) : (
                          <ul className="quest-active-list">
                            {(quests.active_quests ?? []).map((q, i) => (
                              <li key={`${text(q.task_id)}-${i}`} className="quest-active-item">
                                <div className="quest-active-head">
                                  <span className="quest-active-name">{q.display_name || q.name}</span>
                                  {q.category ? <Pill tone="muted">{q.category}</Pill> : null}
                                  {q.hidden ? (
                                    <Pill tone="muted" title="Hidden in the in-game quest panel">
                                      Hidden in panel
                                    </Pill>
                                  ) : null}
                                  {q.tracked ? <Pill tone="gold">Tracked</Pill> : null}
                                </div>
                                <span className="quest-active-objective">
                                  {(q.objectives && q.objectives.length > 0 ? q.objectives.join(' · ') : q.objective) || 'No authored objective description'}
                                </span>
                                <span className="quest-active-meta mono">
                                  T{text(q.task_id)}
                                  {q.step_id !== null && q.step_id !== undefined ? ` / S${text(q.step_id)}` : ''}
                                  {q.area ? ` · ${q.area}` : ''}
                                </span>
                              </li>
                            ))}
                          </ul>
                        )}
                      </div>

                      <div className="dossier-inline-links">
                        <button type="button" className="link-btn" onClick={() => setTab('mail')}>
                          Open quest &amp; mail details <Icon name="arrowRight" size={13} />
                        </button>
                        <a className="link-btn" href={routeHref(`quests?account=${encodeURIComponent(displayName)}`)}>
                          <Icon name="map" size={13} /> Inspect quest
                        </a>
                      </div>
                    </div>
                  )}
                </Section>
              </div>

              <div className="dossier-col">
                <Section
                  title="Wallet"
                  sub="Currency balances resolved to Silver Palace currency names with verified catalog artwork."
                  actions={
                    <span className="meta-stamp">
                      {wallet.length} {wallet.length === 1 ? 'currency' : 'currencies'}
                    </span>
                  }
                >
                  {wallet.length === 0 ? (
                    <EmptyState
                      compact
                      icon="coins"
                      title="No wallet entries"
                      hint={player.wallet === null ? 'The account has no readable wallet block.' : 'No currency balances are stored for this account.'}
                    />
                  ) : (
                    <ul className="wallet-grid">
                      {wallet.map((w, i) => {
                        const resolved = Boolean(w.resolved ?? w.name);
                        const display = w.display_name || w.name || `Money type ${text(w.money_type)}`;
                        return (
                          <li key={`${text(w.money_type)}-${i}`} className="wallet-tile">
                            {w.icon_url ? (
                              <img className="wallet-tile-icon wallet-tile-art" src={w.icon_url} alt="" width={40} height={40} loading="eager" decoding="async" />
                            ) : (
                              <span className="wallet-tile-icon" aria-hidden="true">
                                <Icon name="coins" size={16} />
                              </span>
                            )}
                            <span className="wallet-tile-main">
                              <span className="wallet-tile-label">{display}</span>
                              <span className="wallet-tile-type mono" title="Internal money type identifier">
                                Money type {text(w.money_type)}
                                {w.item_id !== null && w.item_id !== undefined ? ` · Item #${text(w.item_id)}` : ''}
                              </span>
                              {!resolved ? <span className="wallet-tile-unresolved">Currency name unresolved in authored tables</span> : null}
                            </span>
                            <span className="wallet-tile-amount">{fmtNumber(w.amount, true)}</span>
                          </li>
                        );
                      })}
                    </ul>
                  )}
                </Section>

                <Section
                  title="Account standing"
                  sub="Registration, moderation status and online presence from the account directory."
                  actions={
                    <Pill tone={statusTone(detail.status)} dot>
                      {detail.status || 'unknown'}
                    </Pill>
                  }
                >
                  <dl className="kv kv-compact">
                    <div className="kv-row">
                      <dt>Presence</dt>
                      <dd>
                        <Pill tone={player.online ? 'ok' : 'muted'} dot>
                          {player.online ? 'Online' : 'Offline'}
                        </Pill>{' '}
                        <span className="muted-text small">
                          {fmtNumber(sessions.length, true)} active session{sessions.length === 1 ? '' : 's'}
                        </span>
                      </dd>
                    </div>
                    <div className="kv-row">
                      <dt>Registered</dt>
                      <dd title={detail.created_at_ms ? fmtDateTime(detail.created_at_ms) : undefined}>
                        {detail.created_at_ms ? fmtDateTime(detail.created_at_ms) : '—'}
                      </dd>
                    </div>
                    <div className="kv-row">
                      <dt>Last updated</dt>
                      <dd title={detail.updated_at_ms ? fmtDateTime(detail.updated_at_ms) : undefined}>
                        {detail.updated_at_ms ? fmtRelative(detail.updated_at_ms) : '—'}
                      </dd>
                    </div>
                    <div className="kv-row">
                      <dt>Existing account</dt>
                      <dd>{detail.existing_account ? 'Yes' : 'No'}</dd>
                    </div>
                    <div className="kv-row">
                      <dt>Account ID</dt>
                      <dd className="mono break-all">{accountId}</dd>
                    </div>
                  </dl>
                  <div className="dossier-inline-links">
                    <button type="button" className="link-btn" onClick={() => setTab('technical')}>
                      Open technical details &amp; account controls <Icon name="arrowRight" size={13} />
                    </button>
                  </div>
                </Section>
              </div>
            </div>
          </div>
        ) : null}

        {/* --------------------------- Roster & Team --------------------------- */}
        {tab === 'roster' ? (
          <div className="stack-lg">
            <Section
              title="Characters"
              sub="Owned characters on this account. Portraits resolve from the local catalog asset mapping; missing assets keep an explicit emblem."
              actions={
                <span className="meta-stamp">
                  {characters.length} owned · {roster.length} in active roster · {flatMembers.length} in team
                </span>
              }
            >
              {characters.length === 0 ? (
                <EmptyState compact icon="users" title="No characters recorded" hint="No owned characters are stored for this account." />
              ) : (
                <div className="roster-grid">
                  {characters.map((c, i) => {
                    const info = catalog[itemKey(c.character_id)] ?? null;
                    const label = c.name || info?.name || `Character ${text(c.character_id)}`;
                    const rarity = info?.rarity ?? null;
                    const artUrl = c.icon_url || info?.icon_url || null;
                    const inRoster = rosterSet.has(text(c.character_id));
                    const teamInfo = teamByChar.get(text(c.character_id));
                    return (
                      <article className="roster-card" key={`${text(c.inst_id)}-${i}`}>
                        <div className={cx('roster-art', `rarity-${rarityTone(rarity)}`)}>
                          <ItemIcon
                            item={{
                              id: c.character_id,
                              name: label,
                              category: 'characters',
                              rarity,
                              icon_url: artUrl,
                            }}
                            size="lg"
                            portrait
                            className="roster-art-icon"
                          />
                          <span className="roster-level">Lv {fmtNumber(c.level, true)}</span>
                        </div>
                        <div className="roster-body">
                          <span className="roster-name" title={label}>
                            {label}
                          </span>
                          <span className="roster-ids">
                            <span className="mono" title="Character ID">
                              #{text(c.character_id)}
                            </span>
                            <span className="mono" title="Instance ID">
                              inst #{text(c.inst_id)}
                            </span>
                          </span>
                          <div className="roster-tags" aria-label="Ownership and team membership">
                            <span className="roster-tag is-owned">Owned</span>
                            {teamInfo ? (
                              <span className="roster-tag is-team">{teamInfo.leader ? 'Team leader' : `Team ${text(teamInfo.slot)}`}</span>
                            ) : null}
                            {inRoster ? <span className="roster-tag is-roster">Active roster</span> : null}
                          </div>
                          <div className="roster-facts">
                            <span>
                              <span className="mini-label">Break level</span>
                              <span className="mono">{fmtNumber(c.break_level, true)}</span>
                            </span>
                            <EquipmentReference
                              label="Motive stone"
                              reference={c.motive}
                              rawId={c.motive_uniq_id}
                              kind="motive"
                            />
                          </div>
                          <CharacterEquipmentList equipment={c.equipment} />
                          <CharacterTechnicalDetails
                            instId={c.inst_id}
                            characterId={c.character_id}
                            motiveUniqId={c.motive_uniq_id}
                            motive={c.motive}
                            equipment={c.equipment}
                          />
                        </div>
                      </article>
                    );
                  })}
                </div>
              )}
            </Section>

            <Section title="Roster" sub="Characters currently assigned to the active roster — a subset of the owned characters above.">
              {roster.length === 0 ? (
                <p className="muted-text">Roster is empty.</p>
              ) : (
                <div className="chip-row">
                  {roster.map((r, i) => {
                    const info = catalog[itemKey(r)] ?? null;
                    const owned = charById.get(text(r));
                    const label = owned?.name || info?.name || `#${text(r)}`;
                    return (
                      <span className="chip roster-chip" key={`${text(r)}-${i}`} title={`Character #${text(r)}`}>
                        <ItemIcon
                          item={{
                            id: r,
                            name: label,
                            category: 'characters',
                            rarity: info?.rarity ?? null,
                            icon_url: owned?.icon_url || info?.icon_url || null,
                          }}
                          size="xs"
                          className="roster-chip-icon"
                        />
                        <span className="roster-chip-name">{label}</span>
                        <span className="mono muted-text small">#{text(r)}</span>
                      </span>
                    );
                  })}
                </div>
              )}
            </Section>

            <Section title="Team & reactor gems" sub="Active squad slots, socketed gems and reactor gems. The first member is the active team leader; gem names resolve from the catalog.">
              {team.length === 0 && reactorGems.length === 0 ? (
                <EmptyState compact icon="diamond" title="No team or reactor data" hint="No team slot, team members or reactor gems are stored for this account." />
              ) : (
                <div className="stack">
                  {team.length > 0 ? (
                    <div className="team-grid">
                      {team.map((slot, i) => (
                        <div className="team-slot" key={`${text(slot.slot)}-${i}`}>
                          <div className="team-slot-head">
                            <span className="mini-label">Team slot</span>
                            <span className="team-slot-id mono">{text(slot.slot)}</span>
                          </div>
                          {slot.members.length === 0 ? (
                            <p className="muted-text">No members in this slot.</p>
                          ) : (
                            slot.members.map((m, mi) => {
                              const info = catalog[itemKey(m.character_id)] ?? null;
                              const owned = charById.get(text(m.character_id));
                              const label = owned?.name || m.name || info?.name || `Character ${text(m.character_id)}`;
                              const rarity = info?.rarity ?? null;
                              const artUrl = owned?.icon_url || info?.icon_url || null;
                              const isLeader = i === 0 && mi === 0;
                              return (
                                <div className="team-member" key={`${text(m.inst_id)}-${mi}`}>
                                  <div className="team-member-head">
                                    <span className="team-member-id">
                                      <ItemIcon
                                        item={{ id: m.character_id, name: label, category: 'characters', rarity, icon_url: artUrl }}
                                        size="xs"
                                      />
                                      <span className="team-member-name">{label}</span>
                                      {isLeader ? <Pill tone="gold">Leader</Pill> : null}
                                    </span>
                                    <span className="mono muted-text" title="Instance ID">
                                      inst #{text(m.inst_id)}
                                    </span>
                                  </div>
                                  {m.gems.length === 0 ? (
                                    <span className="muted-text small">No gems socketed.</span>
                                  ) : (
                                    <div className="chip-row">
                                      {m.gems.map((g, gi) => (
                                        <span className="gem-chip" key={gi} title={`Item #${text(g.item_id)} · State: ${text(g.state) || '—'}`}>
                                          <span className="gem-slot mono">S{text(g.slot)}</span>
                                          <span className="gem-name">{gemLabel(g.item_id, catalog)}</span>
                                        </span>
                                      ))}
                                    </div>
                                  )}
                                </div>
                              );
                            })
                          )}
                        </div>
                      ))}
                    </div>
                  ) : null}

                  {reactorGems.length > 0 ? (
                    <div>
                      <h3 className="dossier-sub-title">Reactor gems</h3>
                      <div className="table-wrap">
                        <table className="table table-compact">
                          <thead>
                            <tr>
                              <th scope="col">Instance</th>
                              <th scope="col" className="num">
                                Slot
                              </th>
                              <th scope="col">Gem</th>
                              <th scope="col">State</th>
                            </tr>
                          </thead>
                          <tbody>
                            {reactorGems.map((g, i) => (
                              <tr key={`${text(g.inst_id)}-${i}`}>
                                <td className="mono">#{text(g.inst_id)}</td>
                                <td className="num mono">{text(g.slot)}</td>
                                <td>
                                  {gemLabel(g.item_id, catalog)} <span className="mono muted-text small">#{text(g.item_id)}</span>
                                </td>
                                <td>
                                  <DataValue value={g.state} />
                                </td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    </div>
                  ) : null}
                </div>
              )}
            </Section>
          </div>
        ) : null}

        {/* ----------------------------- Inventory ----------------------------- */}
        {tab === 'inventory' ? (
          <Section
            title="Bag"
            sub="Item stacks stored on this account. Names, rarity and icons resolve from the catalog when mapped; unmapped stacks keep an explicit fallback."
            actions={
              <span className="meta-stamp">
                {fmtNumber(inventoryTotal, true)} units across {fmtNumber(inventory.length, true)} stacks
              </span>
            }
          >
            {inventory.length === 0 ? (
              <EmptyState
                compact
                icon="package"
                title="Inventory is empty"
                hint={player.inventory === null ? 'The account has no readable inventory block.' : 'No item stacks are stored for this account.'}
              />
            ) : (
              <div className="stack">
                <div className="inv-toolbar">
                  <div className="search-input inv-search">
                    <Icon name="search" size={15} />
                    <input
                      className="input"
                      type="search"
                      placeholder="Filter stacks by name, category or item ID…"
                      value={invQuery}
                      onChange={(e) => setInvQuery(e.target.value)}
                      aria-label="Filter inventory stacks"
                      autoComplete="off"
                      spellCheck={false}
                    />
                    {invQuery ? (
                      <button type="button" className="search-clear" onClick={() => setInvQuery('')} aria-label="Clear inventory filter">
                        <Icon name="close" size={13} />
                      </button>
                    ) : null}
                  </div>
                  <div className="inv-view">
                    <Segmented
                      ariaLabel="Inventory view"
                      value={invView}
                      onChange={setInvView}
                      options={[
                        { value: 'grid', label: 'Grid', icon: 'grid' },
                        { value: 'list', label: 'List', icon: 'list' },
                      ]}
                    />
                  </div>
                  <span className="inv-count meta-stamp">
                    {fmtNumber(filteredBag.length, true)} of {fmtNumber(bagRows.length, true)} stacks
                  </span>
                </div>

                {filteredBag.length === 0 ? (
                  <EmptyState
                    compact
                    icon="package"
                    title="No stacks match this filter"
                    hint={`No inventory stack matches “${invQuery.trim()}”. Clear the filter to see every stack.`}
                    action={
                      <button type="button" className="btn btn-sm" onClick={() => setInvQuery('')}>
                        Clear filter
                      </button>
                    }
                  />
                ) : invView === 'grid' ? (
                  <ul className="bag-grid">
                    {filteredBag.map(({ inv, i, label, category, rarity, icon_url }) => (
                      <li key={`${text(inv.item_id)}-${i}`} className={cx('bag-cell', `rarity-${rarityTone(rarity)}`)}>
                        <a
                          className="bag-link"
                          href={routeHref(`catalog/item/${encodePath(text(inv.item_id))}`)}
                          title={`Open ${label} in the Game Catalog`}
                        >
                          <span className={cx('bag-art', `rarity-${rarityTone(rarity)}`)}>
                            <ItemIcon
                              item={{ id: inv.item_id, name: label, category, rarity, icon_url }}
                              size="md"
                              className="bag-art-icon"
                            />
                            <span className="bag-qty mono">×{fmtNumber(inv.count, true)}</span>
                          </span>
                          <span className="bag-name">{label}</span>
                          <span className="bag-meta">
                            <span className="bag-cat">{category || 'Uncategorized'}</span>
                            <span className="mono bag-id">#{text(inv.item_id)}</span>
                          </span>
                          {rarity !== null ? (
                            <span className={cx('bag-rarity', `rarity-${rarityTone(rarity)}`)}>
                              <span className="rarity-diamond" aria-hidden="true" />
                              {rarityLabel(rarity)}
                            </span>
                          ) : null}
                        </a>
                      </li>
                    ))}
                  </ul>
                ) : (
                  <ul className="inv-list">
                    {filteredBag.map(({ inv, i, label, category, rarity, icon_url }) => (
                      <li key={`${text(inv.item_id)}-${i}`}>
                        <a
                          className="inv-row"
                          href={routeHref(`catalog/item/${encodePath(text(inv.item_id))}`)}
                          title={`Open ${label} in the Game Catalog`}
                        >
                          <span className={cx('inv-row-art', `rarity-${rarityTone(rarity)}`)}>
                            <ItemIcon item={{ id: inv.item_id, name: label, category, rarity, icon_url }} size="sm" />
                          </span>
                          <span className="inv-row-main">
                            <span className="inv-row-name">{label}</span>
                            <span className="inv-row-meta">
                              <span>{category || 'Uncategorized'}</span>
                              <span className="mono">#{text(inv.item_id)}</span>
                            </span>
                          </span>
                          {rarity !== null ? (
                            <span className={cx('bag-rarity', `rarity-${rarityTone(rarity)}`)}>
                              <span className="rarity-diamond" aria-hidden="true" />
                              {rarityLabel(rarity)}
                            </span>
                          ) : null}
                          <span className="inv-row-qty mono">×{fmtNumber(inv.count, true)}</span>
                        </a>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </Section>
        ) : null}

        {/* -------------------------- Mail & Progress -------------------------- */}
        {tab === 'mail' ? (
          <div className="stack-lg">
            <Section
              title="Quest state"
              sub="Resolved main story, active tracked and side quests, and completed/historical lists. Technical identifiers remain available."
              actions={
                mainQuest ? (
                  <>
                    <Pill tone={mainStatus === 'completed' ? 'ok' : 'gold'}>{mainStatusLabel || 'Recorded'}</Pill>
                    <Pill tone="muted" mono>
                      Task {text(mainQuest.task_id)}
                    </Pill>
                  </>
                ) : null
              }
            >
              {!quests ? (
                <EmptyState compact icon="map" title="No quest state recorded" hint="No readable quest progress is stored for this account." />
              ) : (
                <div className="stack">
                  {mainQuest ? (
                    <>
                      <div className="quest-main-grid">
                        <div className="quest-main-cell">
                          <span className="mini-label">Main story</span>
                          <span className="quest-main-value">{mainQuestName}</span>
                        </div>
                        <div className="quest-main-cell">
                          <span className="mini-label">Status</span>
                          <span className="quest-main-value">{mainStatusLabel || 'Recorded'}</span>
                        </div>
                        <div className="quest-main-cell">
                          <span className="mini-label">Objective</span>
                          <span className="quest-main-value">{mainQuest.objective || 'No authored objective description'}</span>
                        </div>
                        <div className="quest-main-cell">
                          <span className="mini-label">Step</span>
                          <span className="quest-main-value">
                            {mainQuest.step_idx !== null && mainQuest.step_idx !== undefined ? fmtNumber((mainQuest.step_idx ?? 0) + 1, true) : '—'}
                            <span className="muted-text small"> of recorded steps · index {fmtNumber(mainQuest.step_idx, true)}</span>
                          </span>
                        </div>
                      </div>
                      <details className="disclosure">
                        <summary>Main story technical identifiers</summary>
                        <dl className="kv kv-compact">
                          <div className="kv-row">
                            <dt>Task ID</dt>
                            <dd className="mono">{text(mainQuest.task_id)}</dd>
                          </div>
                          <div className="kv-row">
                            <dt>Step ID</dt>
                            <dd className="mono">{mainQuest.step_id !== null && mainQuest.step_id !== undefined ? text(mainQuest.step_id) : '—'}</dd>
                          </div>
                          <div className="kv-row">
                            <dt>Category</dt>
                            <dd>{mainQuest.category || '—'}</dd>
                          </div>
                          <div className="kv-row">
                            <dt>Area</dt>
                            <dd>{mainQuest.area || '—'}</dd>
                          </div>
                          <div className="kv-row">
                            <dt>Set</dt>
                            <dd>{mainQuest.set_name || '—'}</dd>
                          </div>
                        </dl>
                      </details>
                    </>
                  ) : (
                    <p className="muted-text">No main-story cursor is recorded for this account.</p>
                  )}

                  <div>
                    <h3 className="dossier-sub-title">Active side quests and world activities</h3>
                    {(quests.side_tasks_active ?? []).length === 0 ? (
                      <p className="muted-text">No active side quests or world activities.</p>
                    ) : (
                      <div className="table-wrap">
                        <table className="table table-compact">
                          <thead>
                            <tr>
                              <th scope="col">Quest</th>
                              <th scope="col">Objective</th>
                              <th scope="col">Category</th>
                              <th scope="col">Flags</th>
                              <th scope="col">Technical</th>
                            </tr>
                          </thead>
                          <tbody>
                            {(quests.side_tasks_active ?? []).map((t, i) => (
                              <tr key={`${text(t.task_id)}-${i}`}>
                                <td>{t.display_name || t.name || `Quest #${text(t.task_id)}`}</td>
                                <td>
                                  {(t.objectives && t.objectives.length > 0 ? t.objectives.join(' · ') : t.objective) || (
                                    <span className="muted-text">No authored objective text</span>
                                  )}
                                </td>
                                <td>{t.category || 'Point of Interest'}</td>
                                <td>
                                  <span className="pill-row">
                                    {t.tracked ? <Pill tone="gold">Tracked</Pill> : null}
                                    {t.accepted ? <Pill tone="muted">Accepted</Pill> : null}
                                    {t.hidden ? <Pill tone="muted">Hidden in panel</Pill> : null}
                                  </span>
                                </td>
                                <td className="mono">
                                  #{text(t.task_id)} / S{t.step_id !== null && t.step_id !== undefined ? text(t.step_id) : '—'}
                                </td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    )}
                  </div>

                  <div className="grid grid-2">
                    <div className="panel-inset">
                      <span className="mini-label">Tracked quests</span>
                      {(quests.tracked_quests ?? []).length === 0 ? (
                        <p className="muted-text">None recorded.</p>
                      ) : (
                        <ul className="quest-active-list">
                          {(quests.tracked_quests ?? []).map((q, i) => (
                            <li key={`${text(q.task_id)}-${i}`} className="quest-active-item">
                              <div className="quest-active-head">
                                <span className="quest-active-name">{q.display_name || q.name}</span>
                                <Pill tone={q.status === 'completed' ? 'ok' : 'gold'}>
                                  {q.status === 'completed' ? 'Completed' : 'Active'}
                                </Pill>
                              </div>
                              <span className="quest-active-objective">
                                {(q.objectives && q.objectives.length > 0 ? q.objectives.join(' · ') : q.objective) || 'No authored objective description'}
                              </span>
                              <span className="quest-active-meta mono">#{text(q.task_id)}</span>
                            </li>
                          ))}
                        </ul>
                      )}
                    </div>
                    <div className="panel-inset">
                      <span className="mini-label">Accepted quests</span>
                      {(quests.accepted_quests ?? []).length === 0 ? (
                        <p className="muted-text">None recorded.</p>
                      ) : (
                        <ul className="quest-active-list">
                          {(quests.accepted_quests ?? []).map((q, i) => (
                            <li key={`${text(q.task_id)}-${i}`} className="quest-active-item">
                              <div className="quest-active-head">
                                <span className="quest-active-name">{q.display_name || q.name}</span>
                                <Pill tone={q.status === 'completed' ? 'ok' : 'muted'}>
                                  {q.status === 'completed' ? 'Completed' : 'Accepted'}
                                </Pill>
                              </div>
                              <span className="quest-active-objective">
                                {(q.objectives && q.objectives.length > 0 ? q.objectives.join(' · ') : q.objective) || 'No authored objective description'}
                              </span>
                              <span className="quest-active-meta mono">#{text(q.task_id)}</span>
                            </li>
                          ))}
                        </ul>
                      )}
                    </div>
                  </div>

                  <details className="disclosure">
                    <summary>Raw progression lists (technical)</summary>
                    <div className="grid grid-2">
                      <div className="panel-inset">
                        <span className="mini-label">Accepted task IDs</span>
                        <DataValue value={quests.accepted_tasks} empty="None recorded" />
                      </div>
                      <div className="panel-inset">
                        <span className="mini-label">Tracked task IDs</span>
                        <DataValue value={quests.tracked_tasks} empty="None recorded" />
                      </div>
                    </div>
                  </details>
                </div>
              )}
            </Section>

            <Section
              title="Mailbox"
              sub="Admin mail, mailbox claim state and Welcome deliveries recorded for this account."
              actions={
                <span className="pill-row">
                  <Pill tone="muted" mono>
                    {fmtNumber(adminMails.length, true)} admin mail
                  </Pill>
                  <Pill tone="muted" mono>
                    {fmtNumber(claims.length, true)} claim{claims.length === 1 ? '' : 's'}
                  </Pill>
                </span>
              }
            >
              {!mail ? (
                <EmptyState compact icon="mail" title="No mail state" hint="No mailbox claim data is recorded for this account." />
              ) : (
                <div className="stack">
                  <div className="mail-counts">
                    <div className="mail-count">
                      <span className="mail-count-icon" aria-hidden="true">
                        <Icon name="mail" size={15} />
                      </span>
                      <span className="mail-count-body">
                        <span className="mini-label">Admin mail</span>
                        <span className="mail-count-value mono">{fmtNumber(adminMails.length, true)}</span>
                      </span>
                    </div>
                    <div className="mail-count">
                      <span className="mail-count-icon" aria-hidden="true">
                        <Icon name="inbox" size={15} />
                      </span>
                      <span className="mail-count-body">
                        <span className="mini-label">Claim rows</span>
                        <span className="mail-count-value mono">{fmtNumber(claims.length, true)}</span>
                      </span>
                    </div>
                    <div className="mail-count">
                      <span className="mail-count-icon" aria-hidden="true">
                        <Icon name="gift" size={15} />
                      </span>
                      <span className="mail-count-body">
                        <span className="mini-label">Welcome deliveries</span>
                        <span className="mail-count-value mono">{fmtNumber(welcome.length, true)}</span>
                      </span>
                    </div>
                    <div className="mail-count">
                      <span className="mail-count-icon" aria-hidden="true">
                        <Icon name="check" size={15} />
                      </span>
                      <span className="mail-count-body">
                        <span className="mini-label">Claimed / deleted IDs</span>
                        <span className="mail-count-value mono">
                          {fmtNumber(claimedIds.length, true)} / {fmtNumber(deletedIds.length, true)}
                        </span>
                      </span>
                    </div>
                  </div>

                  <div>
                    <h3 className="dossier-sub-title">Admin / Sparrow mail</h3>
                    {adminMails.length === 0 ? (
                      <p className="muted-text">No admin mail has been delivered to this account yet.</p>
                    ) : (
                      <div className="table-wrap">
                        <table className="table table-compact">
                          <thead>
                            <tr>
                              <th scope="col">Mail</th>
                              <th scope="col">Subject</th>
                              <th scope="col">Sender</th>
                              <th scope="col">Created</th>
                              <th scope="col">Delivered</th>
                              <th scope="col">Claimed</th>
                            </tr>
                          </thead>
                          <tbody>
                            {adminMails.map((m) => (
                              <tr key={m.mail_id}>
                                <td className="mono">#{m.mail_id}</td>
                                <td>{m.subject || '—'}</td>
                                <td>{m.sender || '—'}</td>
                                <td>{m.created_at_ms ? fmtDateTime(m.created_at_ms) : '—'}</td>
                                <td>
                                  {m.delivered_at_ms ? (
                                    <span title={fmtDateTime(m.delivered_at_ms)}>{fmtRelative(m.delivered_at_ms)}</span>
                                  ) : m.delivered ? (
                                    'Yes'
                                  ) : (
                                    '—'
                                  )}
                                </td>
                                <td>
                                  <Pill tone={m.claimed ? 'ok' : 'muted'} dot>
                                    {m.claimed ? 'Claimed' : 'Unclaimed'}
                                  </Pill>
                                </td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    )}
                  </div>

                  <div>
                    <h3 className="dossier-sub-title">Mailbox claim state</h3>
                    {claims.length === 0 ? (
                      <p className="muted-text">No mailbox claim rows are recorded for this account.</p>
                    ) : (
                      <div className="table-wrap">
                        <table className="table table-compact">
                          <thead>
                            <tr>
                              <th scope="col">Mail</th>
                              <th scope="col">Welcome mode</th>
                              <th scope="col">Entitlement</th>
                              <th scope="col">Delivered</th>
                              <th scope="col">Read</th>
                              <th scope="col">Claimed</th>
                              <th scope="col">Deleted</th>
                            </tr>
                          </thead>
                          <tbody>
                            {claims.map((c) => (
                              <tr key={`${c.mail_id}-${c.account_id ?? c.account}`}>
                                <td className="mono">#{c.mail_id}</td>
                                <td>{c.welcome_mode || '—'}</td>
                                <td className="mono">{c.entitlement_key || '—'}</td>
                                <td>{c.delivered_at_ms ? fmtDateTime(c.delivered_at_ms) : '—'}</td>
                                <td>{c.read_at_ms ? fmtDateTime(c.read_at_ms) : '—'}</td>
                                <td>{c.claimed_at_ms ? fmtDateTime(c.claimed_at_ms) : '—'}</td>
                                <td>{c.deleted_at_ms ? fmtDateTime(c.deleted_at_ms) : '—'}</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    )}
                  </div>

                  <div>
                    <h3 className="dossier-sub-title">Welcome deliveries</h3>
                    {welcome.length === 0 ? (
                      <p className="muted-text">No Welcome deliveries are recorded for this account.</p>
                    ) : (
                      <div className="table-wrap">
                        <table className="table table-compact">
                          <thead>
                            <tr>
                              <th scope="col">Mail</th>
                              <th scope="col">Mode</th>
                              <th scope="col">Entitlement</th>
                              <th scope="col">Delivered</th>
                              <th scope="col">Claimed</th>
                              <th scope="col">Expires</th>
                            </tr>
                          </thead>
                          <tbody>
                            {welcome.map((w) => (
                              <tr key={w.mail_id}>
                                <td className="mono">#{w.mail_id}</td>
                                <td>{w.mode}</td>
                                <td className="mono">{w.entitlement_key}</td>
                                <td>{w.delivered_at_ms ? fmtDateTime(w.delivered_at_ms) : '—'}</td>
                                <td>{w.claimed_at_ms ? fmtDateTime(w.claimed_at_ms) : '—'}</td>
                                <td>{w.expires_at_ms ? fmtDateTime(w.expires_at_ms) : 'No expiry'}</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    )}
                  </div>

                  {claimedIds.length > 0 ? (
                    <div className="chip-wrap">
                      <span className="mini-label">Claimed mailbox IDs</span>
                      <div className="chip-row">
                        {claimedIds.slice(0, 40).map((mid, i) => (
                          <span className="chip mono" key={i}>
                            {text(mid)}
                          </span>
                        ))}
                        {claimedIds.length > 40 ? <span className="dv-more">+{claimedIds.length - 40} more</span> : null}
                      </div>
                    </div>
                  ) : null}
                </div>
              )}
            </Section>
          </div>
        ) : null}

        {/* ------------------------------ Technical ----------------------------- */}
        {tab === 'technical' ? (
          <div className="stack-lg">
            <Section title="Account & identifiers" sub="Raw identifiers and account metadata; player-facing summaries stay in the other tabs.">
              <dl className="tech-grid">
                <dt>Account</dt>
                <dd className="mono">{displayName}</dd>
                <dt>Account ID</dt>
                <dd>
                  <span className="mono break-all">{accountId}</span> <CopyButton value={accountId} label="account ID" />
                </dd>
                <dt>Status</dt>
                <dd>
                  <Pill tone={statusTone(detail.status)} dot>
                    {detail.status || 'unknown'}
                  </Pill>
                </dd>
                <dt>UID</dt>
                <dd className="mono">{player.uid !== null ? text(player.uid) : '—'}</dd>
                <dt>Role ID</dt>
                <dd className="mono">{text(detail.role_id)}</dd>
                <dt>State revision</dt>
                <dd className="mono">{text(detail.state_rev)}</dd>
                <dt>Existing account</dt>
                <dd>{detail.existing_account ? 'Yes' : 'No'}</dd>
                <dt>Mutation gate</dt>
                <dd>
                  {protectedAccount ? (
                    <Pill tone="muted" icon="lock" title={actionDisabledNote}>
                      Protected account — mutations refused
                    </Pill>
                  ) : (
                    <span className="muted-text">Not protected</span>
                  )}
                </dd>
                <dt>Created</dt>
                <dd>{detail.created_at_ms ? fmtDateTime(detail.created_at_ms) : '—'}</dd>
                <dt>Updated</dt>
                <dd>{detail.updated_at_ms ? fmtDateTime(detail.updated_at_ms) : '—'}</dd>
                <dt>Account class</dt>
                <dd>
                  {detailClass ? (
                    <>
                      <span className={cx('pl-class', `pl-class-${detailClass}`)}>{CLASS_LABEL[detailClass]}</span>
                      <span className="muted-text small"> · heuristic classification: {classBasis || CLASS_MEANING[detailClass]}</span>
                    </>
                  ) : (
                    <span className="dv-empty">Not reported by the backend</span>
                  )}
                </dd>
                <dt>Location</dt>
                <dd>
                  {mapDisplay !== '—' ? <span>{mapDisplay} </span> : null}
                  {mapKindLabel ? <span>{mapKindLabel} </span> : null}
                  <span className="mono">{hasMapId ? `#${text(player.map_id)}` : '—'}</span>
                </dd>
                <dt>Main story cursor</dt>
                <dd>
                  {mainQuestName ? <span>{mainQuestName} </span> : null}
                  {mainStatusLabel ? <span>({mainStatusLabel}) </span> : null}
                  <span className="mono">
                    {mainQuest
                      ? `T${text(mainQuest.task_id)} / S${mainQuest.step_id !== null && mainQuest.step_id !== undefined ? text(mainQuest.step_id) : '—'}`
                      : '—'}
                  </span>
                </dd>
                <dt>Active quest</dt>
                <dd>
                  {activeQuestName ? <span>{activeQuestName} </span> : null}
                  <span className="mono">{primaryActive ? `T${text(primaryActive.task_id)}` : '—'}</span>
                </dd>
                <dt>Database mode</dt>
                <dd>
                  <Pill tone="info" icon="database">
                    PostgreSQL read models
                  </Pill>
                </dd>
              </dl>
            </Section>

            <Section
              title="Account administration"
              sub="Server-owned account moderation, session revocation and credential recovery."
              actions={
                admin ? (
                  protectedAccount ? (
                    <Pill tone="muted" icon="lock">
                      Protected account
                    </Pill>
                  ) : (
                    <Pill tone={canMutate ? 'ok' : 'warn'} dot>
                      {canMutate ? 'Server account API ready' : 'Controls unavailable'}
                    </Pill>
                  )
                ) : (
                  <Pill tone="muted" icon="lock">
                    Owner or admin required
                  </Pill>
                )
              }
            >
              <div className="stack">
                {protectedAccount ? (
                  <InlineAlert tone="warn" compact icon="lock" title="Protected account — mutations refused">
                    {detail.mutation_gate ||
                      'Blueprint refuses status, session and credential mutations for this protected account before calling the server account API.'}
                  </InlineAlert>
                ) : !admin ? (
                  <InlineAlert tone="warn" compact icon="lock" title="Account controls are unavailable">
                    Only owner and admin roles can moderate accounts, revoke sessions or reset credentials.
                  </InlineAlert>
                ) : !canMutate ? (
                  <InlineAlert tone="warn" compact icon="ban" title="Account controls are unavailable">
                    The server account API URL and scoped service token are not configured. Account changes fail closed until the API is configured.
                  </InlineAlert>
                ) : (
                  <p className="muted-text">
                    Every action is proxied to the server account API with the scoped service token. Status changes require the account UUID as a typed
                    confirmation; credential resets are shown once and never logged.
                  </p>
                )}
                <div className="pill-row">
                  <button type="button" className="btn btn-sm btn-danger" onClick={() => setActionDialog('suspend')} disabled={!canMutate}>
                    Suspend
                  </button>
                  <button type="button" className="btn btn-sm" onClick={() => setActionDialog('restore')} disabled={!canMutate}>
                    Restore
                  </button>
                  <button type="button" className="btn btn-sm btn-danger" onClick={() => setActionDialog('disable')} disabled={!canMutate}>
                    Disable
                  </button>
                  <button type="button" className="btn btn-sm btn-danger" onClick={() => setActionDialog('delete')} disabled={!canMutate}>
                    Delete
                  </button>
                  <button type="button" className="btn btn-sm" onClick={() => setRevokeOpen(true)} disabled={!canMutate}>
                    Revoke sessions
                  </button>
                  <button type="button" className="btn btn-sm" onClick={() => setResetOpen(true)} disabled={!canMutate}>
                    Reset credential
                  </button>
                </div>
              </div>
            </Section>

            <Section
              title="Online sessions"
              sub="Active online session leases recorded for this account."
              actions={<span className="meta-stamp">{sessions.length} active</span>}
            >
              {sessions.length === 0 ? (
                <EmptyState compact icon="activity" title="No active sessions" hint="No unexpired online session lease is recorded for this account." />
              ) : (
                <div className="table-wrap">
                  <table className="table table-compact">
                    <thead>
                      <tr>
                        <th scope="col">Session</th>
                        <th scope="col">Process</th>
                        <th scope="col">Last seen</th>
                        <th scope="col">Lease expires</th>
                        <th scope="col">State</th>
                      </tr>
                    </thead>
                    <tbody>
                      {sessions.map((s) => (
                        <tr key={s.session_id}>
                          <td className="mono" title={`${s.session_id} · instance ${s.instance_id}`}>
                            {s.session_id.slice(0, 8)}… {s.conn_id !== null ? `· conn ${s.conn_id}` : ''}
                          </td>
                          <td>
                            {s.process_kind}
                            {s.pid !== null ? ` · PID ${s.pid}` : ''}
                          </td>
                          <td>{fmtDateTime(s.last_seen_at_ms)}</td>
                          <td>{fmtDateTime(s.lease_expires_at_ms)}</td>
                          <td>
                            <Pill tone="ok" dot>
                              {s.state}
                            </Pill>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </Section>

            <Section
              title="Account snapshots"
              sub="Point-in-time save snapshots recorded for this account. Metadata is readable; create and restore are server-owned."
              actions={<span className="meta-stamp">{snapshotItems.length} snapshots</span>}
            >
              <div className="stack">
                <InlineAlert tone={snapshots?.available ? 'info' : 'warn'} compact title="Snapshot metadata is read-only">
                  {snapshots?.reason || 'Snapshot metadata is readable without payload; create and restore remain server-owned.'}
                </InlineAlert>
                {snapshotItems.length === 0 ? (
                  <p className="muted-text">No snapshot metadata rows are recorded for this account.</p>
                ) : (
                  <div className="table-wrap">
                    <table className="table table-compact">
                      <thead>
                        <tr>
                          <th scope="col">Snapshot</th>
                          <th scope="col">Name</th>
                          <th scope="col">Source</th>
                          <th scope="col">Created</th>
                          <th scope="col">SHA-256</th>
                        </tr>
                      </thead>
                      <tbody>
                        {snapshotItems.map((s) => (
                          <tr key={s.snapshot_id}>
                            <td className="mono">{s.snapshot_id}</td>
                            <td>{s.name}</td>
                            <td>{s.source}</td>
                            <td>{s.created_at_ms ? fmtDateTime(s.created_at_ms) : '—'}</td>
                            <td className="mono" title={s.sha256}>
                              {s.sha256.slice(0, 12)}…
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </div>
            </Section>

            <Section
              title="Database persistence & diagnostics"
              sub="Read models, view grants and mutation boundaries for database mode."
              actions={
                <Pill tone={gameplay?.available ? 'ok' : 'warn'} dot>
                  {gameplay?.available ? 'read-only' : 'unavailable'}
                </Pill>
              }
            >
              <div className="stack">
                {gameplay?.available ? (
                  <InlineAlert tone="info" compact title="Read-only gameplay views">
                    {gameplay.note || 'Gameplay state is read from least-privilege views; mutations remain server-owned.'}
                  </InlineAlert>
                ) : (
                  <InlineAlert tone="warn" compact icon="ban" title="Gameplay read models are unavailable">
                    {gameplay?.reason || 'Gameplay views are not selectable for this role; local save files are never read in database mode.'}
                  </InlineAlert>
                )}
                <p className="muted-text">
                  Developer Mode direct item/wallet edits are disabled in database mode and fail closed. Local save files are never read or written.
                </p>
                <details className="disclosure" open>
                  <summary>Read models and persistence boundary</summary>
                  <dl className="kv kv-compact">
                    <div className="kv-row">
                      <dt>Account ID</dt>
                      <dd className="mono">{accountId}</dd>
                    </div>
                    <div className="kv-row">
                      <dt>Read-only</dt>
                      <dd>{gameplay?.read_only ? 'Yes — gameplay mutations are server-owned' : 'Not reported'}</dd>
                    </div>
                    {Array.isArray(gameplay?.source) && gameplay.source.length > 0 ? (
                      <div className="kv-row">
                        <dt>Gameplay sources</dt>
                        <dd className="mono">{gameplay.source.map((v) => text(v)).join(', ')}</dd>
                      </div>
                    ) : null}
                    {Array.isArray(gameplay?.unavailable_surfaces) && gameplay.unavailable_surfaces.length > 0 ? (
                      <div className="kv-row">
                        <dt>Unavailable surfaces</dt>
                        <dd className="mono">{gameplay.unavailable_surfaces.map((v) => text(v)).join(', ')}</dd>
                      </div>
                    ) : null}
                    <div className="kv-row">
                      <dt>Read views</dt>
                      <dd>
                        {readViews.length > 0 ? (
                          <div className="chip-row">
                            {readViews.map((v) => (
                              <span className="chip mono" key={v}>
                                {v}
                              </span>
                            ))}
                          </div>
                        ) : (
                          <span className="muted-text">Not reported</span>
                        )}
                      </dd>
                    </div>
                    {text(persistence.gameplay_read_models) ? (
                      <div className="kv-row">
                        <dt>Gameplay read models</dt>
                        <dd>{text(persistence.gameplay_read_models)}</dd>
                      </div>
                    ) : null}
                    <div className="kv-row">
                      <dt>Persistence boundary</dt>
                      <dd>
                        Blueprint holds read-only grants on game views and writes only admin configuration tables. Account, session, credential and invite
                        changes are proxied to the server account API. Local save files are never read in database mode.
                      </dd>
                    </div>
                  </dl>
                </details>
              </div>
            </Section>

            <Section
              title="Recent admin audit"
              sub="Admin audit rows targeting this account."
              actions={<span className="meta-stamp">{auditRows.length} recent rows</span>}
            >
              {auditRows.length === 0 ? (
                <EmptyState
                  compact
                  icon="scroll"
                  title="No admin audit rows for this account"
                  hint="Database audit rows target the account UUID; recent local Blueprint actions appear on the Audit page."
                />
              ) : (
                <div className="table-wrap">
                  <table className="table table-compact">
                    <thead>
                      <tr>
                        <th scope="col">When</th>
                        <th scope="col">Actor</th>
                        <th scope="col">Action</th>
                        <th scope="col">Result</th>
                        <th scope="col">Detail</th>
                      </tr>
                    </thead>
                    <tbody>
                      {auditRows.map((a) => (
                        <tr key={String(a.id)}>
                          <td>{fmtDateTime(a.ts_ms)}</td>
                          <td className="mono">{a.actor}</td>
                          <td className="mono">{a.action}</td>
                          <td>{a.result}</td>
                          <td>
                            <DataValue value={a.detail} />
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </Section>
          </div>
        ) : null}
      </div>

      {(['suspend', 'restore', 'disable', 'delete'] as DetailAction[]).map((action) => {
        const meta = actionMeta[action];
        return (
          <ConfirmDialog
            key={action}
            open={actionDialog === action}
            title={meta.title}
            eyebrow="Server account API"
            tone={meta.tone}
            confirmWord={accountId}
            confirmLabel={meta.label}
            busy={busy}
            error={actionError}
            disabled={!canMutate}
            disabledNote={actionDisabledNote}
            onCancel={() => {
              if (!busy) {
                setActionDialog(null);
                setActionError(null);
              }
            }}
            onConfirm={() => void runStatus(action, accountId)}
            size="md"
          >
            <p>{meta.description}</p>
            <Field label="Reason (optional)" htmlFor={`status-reason-${action}`} hint="Captured in Blueprint audit metadata; at most 500 characters.">
              <input
                id={`status-reason-${action}`}
                className="input"
                type="text"
                value={reason}
                maxLength={500}
                onChange={(e) => setReason(e.target.value)}
                placeholder="e.g. support request #123"
              />
            </Field>
            <p className="muted-text small">
              The server account API receives the action and your typed confirmation echo <span className="mono">{accountId}</span>.
            </p>
          </ConfirmDialog>
        );
      })}

      <ConfirmDialog
        open={revokeOpen}
        title="Revoke active sessions"
        eyebrow="Server account API"
        tone="danger"
        confirmWord="REVOKE SESSIONS"
        confirmLabel="Revoke sessions"
        busy={busy}
        error={actionError}
        disabled={!canMutate}
        disabledNote={actionDisabledNote}
        onCancel={() => {
          if (!busy) {
            setRevokeOpen(false);
            setActionError(null);
          }
        }}
        onConfirm={() => void runRevoke()}
      >
        <p>
          Revokes every active online session for <span className="mono">{displayName}</span> through the server account API. The player must sign in
          again.
        </p>
      </ConfirmDialog>

      <ConfirmDialog
        open={resetOpen}
        title="Reset credential"
        eyebrow="Server account API"
        tone="danger"
        confirmWord="RESET CREDENTIAL"
        confirmLabel="Reset credential"
        busy={busy}
        error={actionError}
        disabled={!canMutate}
        disabledNote={actionDisabledNote}
        onCancel={() => {
          if (!busy) {
            setResetOpen(false);
            setActionError(null);
          }
        }}
        onConfirm={() => void runReset()}
        size="md"
      >
        <p>
          Revokes active sessions and issues a single-use enrollment ticket for <span className="mono">{displayName}</span>. The ticket is returned once
          and is never logged or audited.
        </p>
        <Field label="Ticket expiry (seconds)" htmlFor="reset-expires" hint="1–604800 seconds; defaults to 600.">
          <input
            id="reset-expires"
            className="input mono"
            type="number"
            min={1}
            max={604800}
            value={resetExpires}
            onChange={(e) => setResetExpires(e.target.value)}
          />
        </Field>
        <label className="field-label" htmlFor="reset-must-change">
          <input
            id="reset-must-change"
            type="checkbox"
            checked={resetMustChange}
            onChange={(e) => setResetMustChange(e.target.checked)}
          />{' '}
          Require credential change at next sign-in
        </label>
      </ConfirmDialog>

      <Modal
        open={secretResult !== null}
        onClose={() => setSecretResult(null)}
        title={secretResult?.title || 'One-time credential'}
        eyebrow="Shown once"
        size="md"
        footer={
          <button type="button" className="btn btn-primary" onClick={() => setSecretResult(null)}>
            I have copied it
          </button>
        }
      >
        {secretResult ? (
          <div className="stack">
            <InlineAlert tone="warn" compact icon="key" title="One-time secret">
              {secretResult.note}
            </InlineAlert>
            <div className="pill-row">
              <span className="mono">{secretResult.value || '—'}</span>
              {secretResult.value ? <CopyButton value={secretResult.value} label={secretResult.label} /> : null}
            </div>
          </div>
        ) : null}
      </Modal>
    </div>
  );
}

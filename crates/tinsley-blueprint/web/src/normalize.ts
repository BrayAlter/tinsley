// Defensive normalisers for API payloads. They keep the UI stable when optional
// fields are missing and never invent values — absent data stays null / empty.

import { FALLBACK_ENVIRONMENT } from './types';
import { asArray, text, toNum } from './format';
import type {
  AdminSummary,
  AdminsResponse,
  AuditEntry,
  BuildsInfo,
  CapabilitiesMeta,
  CapabilitiesResponse,
  CatalogItem,
  CatalogItemDetail,
  CatalogMeta,
  CatalogPage,
  CheckpointDetail,
  CheckpointSummary,
  CloneResult,
  EconomyProfile,
  EconomyProfilesResponse,
  EnvironmentInfo,
  Feature,
  FoundryBlocker,
  FoundryDataset,
  FoundryRecording,
  FoundrySummary,
  Id,
  LogEntry,
  LogsResponse,
  MailDelivery,
  MailPreview,
  MailSendResponse,
  MonitorHistory,
  MonitorHistorySample,
  MonitorStatus,
  PlayerDetail,
  PlayerListResponse,
  PlayerSummary,
  PlayerTeamSlot,
  RewardPolicy,
  RewardPreview,
  RewardSourceRule,
  ResolvedLocation,
  ResolvedQuest,
  RestoreResult,
  ResolvedEquipment,
  ServiceStatus,
  ProcessSnapshot,
  OverviewTelemetry,
  VerifyResult,
} from './types';

type Rec = Record<string, unknown>;

export function rec(value: unknown): Rec {
  return value && typeof value === 'object' && !Array.isArray(value) ? (value as Rec) : {};
}

function str(value: unknown, fallback = ''): string {
  if (typeof value === 'string') return value;
  if (typeof value === 'number' || typeof value === 'boolean') return String(value);
  return fallback;
}

function nullableStr(value: unknown): string | null {
  if (value === null || value === undefined) return null;
  const s = text(value);
  return s === '' ? null : s;
}

function idOrNull(value: unknown): Id | null {
  if (typeof value === 'number' && Number.isSafeInteger(value)) return value;
  if (typeof value === 'string' && value !== '') return value;
  return null;
}

/**
 * Opaque 64-bit identifiers are exact decimal strings. Legacy numeric payloads
 * are accepted only while the parsed number is still a safe integer; unsafe
 * numbers have already been rounded by JSON.parse and are rejected rather than
 * silently rendered as a different identifier.
 */
function idStringOrNull(value: unknown): string | null {
  if (typeof value === 'number') {
    return Number.isSafeInteger(value) ? String(value) : null;
  }
  if (typeof value === 'string' && value.trim() !== '') return value.trim();
  return null;
}

function idString(value: unknown, fallback = '—'): string {
  return idStringOrNull(value) ?? fallback;
}

function idValue(value: unknown, fallback: Id = '—'): Id {
  return idOrNull(value) ?? fallback;
}

export function normalizeResolvedEquipment(raw: unknown): ResolvedEquipment | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const r = rec(raw);
  const status = nullableStr(r.status) ?? 'unresolved';
  return {
    status,
    uniq_id: idStringOrNull(r.uniq_id),
    kind: nullableStr(r.kind),
    item_id: idStringOrNull(r.item_id),
    name: nullableStr(r.name),
    icon_url: nullableStr(r.icon_url),
    level: toNum(r.level),
    rarity: toNum(r.rarity),
    verified: Boolean(r.verified),
    resolved: Boolean(r.resolved),
    source: nullableStr(r.source),
    metadata: r.metadata && typeof r.metadata === 'object' && !Array.isArray(r.metadata)
      ? (r.metadata as Record<string, unknown>)
      : null,
  };
}

/* Capabilities */

export function normalizeCapabilities(raw: unknown): Feature[] {
  const obj = rec(raw);
  return asArray<unknown>(obj.features ?? raw)
    .map((f) => {
      const r = rec(f);
      const status = str(r.status, 'unavailable');
      const techRaw = r.technical && typeof r.technical === 'object' && !Array.isArray(r.technical) ? rec(r.technical) : null;
      const diagRaw = r.diagnostics && typeof r.diagnostics === 'object' && !Array.isArray(r.diagnostics) ? rec(r.diagnostics) : null;
      const list = (value: unknown): string[] | undefined =>
        Array.isArray(value) ? value.map((v) => text(v)).filter(Boolean) : undefined;
      const feature: Feature = {
        id: str(r.id),
        label: str(r.label, str(r.id)),
        status: (['implemented', 'partial', 'unavailable', 'evidence_blocked'].includes(status) ? status : 'unavailable') as Feature['status'],
        note: str(r.note),
      };
      if (techRaw) {
        feature.technical = {
          mode: nullableStr(techRaw.mode) ?? undefined,
          endpoints: list(techRaw.endpoints),
          storage: list(techRaw.storage),
          migrations: list(techRaw.migrations),
          implementation: nullableStr(techRaw.implementation) ?? undefined,
        };
      }
      if (diagRaw) {
        feature.diagnostics = {
          blockers: list(diagRaw.blockers),
          failure_mode: nullableStr(diagRaw.failure_mode) ?? undefined,
        };
      }
      return feature;
    })
    .filter((f) => f.id !== '' || f.label !== '');
}

export function normalizeCapabilitiesMeta(raw: unknown): CapabilitiesMeta {
  const obj = rec(raw);
  const out: CapabilitiesMeta = {};
  const mode = nullableStr(obj.mode);
  if (mode) out.mode = mode;
  if (typeof obj.database_mode === 'boolean') out.database_mode = obj.database_mode;
  if (typeof obj.account_api_configured === 'boolean') out.account_api_configured = obj.account_api_configured;
  const phase = nullableStr(obj.phase);
  if (phase) out.phase = phase;
  const stage = nullableStr(obj.stage);
  if (stage) out.stage = stage;
  const schema = toNum(obj.capability_schema);
  if (schema !== null) out.capability_schema = schema;
  return out;
}

export function normalizeCapabilitiesResponse(raw: unknown): CapabilitiesResponse {
  return { ...normalizeCapabilitiesMeta(raw), features: normalizeCapabilities(raw) };
}

/* Services */

export function normalizeServices(raw: unknown): ServiceStatus[] {
  const obj = rec(raw);
  const list = Array.isArray(raw) ? raw : asArray<unknown>(obj.services);
  return list
    .map((s) => {
      const r = rec(s);
      return {
        id: str(r.id),
        label: str(r.label, str(r.id, 'Service')),
        port: toNum(r.port),
        healthy: Boolean(r.healthy),
        pid: toNum(r.pid),
        detail: r.detail ?? null,
        ownership: nullableStr(r.ownership),
        owned: typeof r.owned === 'boolean' ? r.owned : null,
        lifecycle_state: nullableStr(r.lifecycle_state),
        desired_state: nullableStr(r.desired_state),
        last_transition_ms: toNum(r.last_transition_ms),
        lifecycle_reason: nullableStr(r.lifecycle_reason),
      } satisfies ServiceStatus;
    })
    .filter((s) => s.id !== '');
}

/* Environment & auth status */

const ENVIRONMENT_IDS = ['isolated', 'staging', 'live'] as const;

/**
 * Reads the backend-reported environment defensively. Absent or malformed data
 * falls back to the explicit "Environment unknown" state; never inferred.
 */
export function normalizeEnvironment(raw: unknown): EnvironmentInfo {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return { ...FALLBACK_ENVIRONMENT };
  const r = rec(raw);
  const id = str(r.id).trim().toLowerCase();
  if (!id) return { ...FALLBACK_ENVIRONMENT };
  const known = (ENVIRONMENT_IDS as readonly string[]).includes(id);
  const label = str(r.label).trim();
  const isLive = typeof r.is_live === 'boolean' ? r.is_live : id === 'live';
  return {
    id: known ? id : str(r.id).trim(),
    label: label || (known ? (id === 'live' ? 'Live Tinsley' : id === 'staging' ? 'Staging' : 'Isolated development') : id),
    description: str(r.description).trim(),
    is_live: isLive,
  };
}

export function normalizeAuthStatus(raw: unknown): import('./types').AuthStatus {
  const o = rec(raw);
  const relRaw = o.release && typeof o.release === 'object' && !Array.isArray(o.release) ? rec(o.release) : null;
  const release = relRaw
    ? {
        phase: nullableStr(relRaw.phase) ?? undefined,
        stage: nullableStr(relRaw.stage) ?? undefined,
        version: nullableStr(relRaw.version) ?? undefined,
        mode: nullableStr(relRaw.mode) ?? undefined,
        commit_short: nullableStr(relRaw.commit_short) ?? undefined,
        commit_source: nullableStr(relRaw.commit_source) ?? undefined,
        branch: nullableStr(relRaw.branch) ?? undefined,
        working_tree_dirty: typeof relRaw.working_tree_dirty === 'boolean' ? relRaw.working_tree_dirty : null,
        build_time_ms: toNum(relRaw.build_time_ms),
        verified_tag: nullableStr(relRaw.verified_tag) ?? undefined,
      }
    : null;
  return {
    initialized: Boolean(o.initialized),
    product: str(o.product),
    tagline: str(o.tagline),
    environment: normalizeEnvironment(o.environment),
    phase: nullableStr(o.phase) ?? undefined,
    stage: nullableStr(o.stage) ?? undefined,
    version: nullableStr(o.version) ?? undefined,
    release,
  };
}

/* Semantic metadata helpers */

export function normalizeProcessSnapshot(raw: unknown): ProcessSnapshot | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const r = rec(raw);
  const pid = toNum(r.pid);
  if (pid === null) return null;
  return {
    pid,
    name: str(r.name, 'process'),
    cpu_percent: toNum(r.cpu_percent),
    memory_mb: toNum(r.memory_mb),
    uptime_s: toNum(r.uptime_s),
    creation_time_ms: toNum(r.creation_time_ms),
  };
}

export function normalizeLocation(raw: unknown): ResolvedLocation | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const r = rec(raw);
  const mapId = idOrNull(r.map_id);
  if (mapId === null) return null;
  return {
    map_id: mapId,
    name: nullableStr(r.name),
    display_name: nullableStr(r.display_name),
    kind: nullableStr(r.kind),
    kind_label: nullableStr(r.kind_label),
    region_name: nullableStr(r.region_name),
    subregion_name: nullableStr(r.subregion_name),
    resolved: Boolean(r.resolved),
    source: nullableStr(r.source),
  };
}

export function normalizeResolvedQuest(raw: unknown): ResolvedQuest | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const r = rec(raw);
  const taskId = idOrNull(r.task_id);
  if (taskId === null) return null;
  const name = nullableStr(r.name);
  const displayName = nullableStr(r.display_name) ?? name ?? `Quest #${text(taskId)}`;
  return {
    task_id: taskId,
    name,
    display_name: displayName,
    resolved: r.resolved === undefined ? name !== null : Boolean(r.resolved),
    category: nullableStr(r.category),
    category_id: toNum(r.category_id),
    kind: nullableStr(r.kind),
    description: nullableStr(r.description),
    subtitle: nullableStr(r.subtitle),
    area: nullableStr(r.area),
    set_name: nullableStr(r.set_name),
    set_title: nullableStr(r.set_title),
    hidden: Boolean(r.hidden),
    source: nullableStr(r.source),
    status: nullableStr(r.status),
    step_idx: toNum(r.step_idx),
    step_id: idOrNull(r.step_id),
    objective: nullableStr(r.objective),
    objectives: Array.isArray(r.objectives) ? r.objectives.map((o) => text(o)).filter(Boolean) : null,
    unresolved_actions: toNum(r.unresolved_actions),
    objective_resolved: typeof r.objective_resolved === 'boolean' ? r.objective_resolved : null,
    origin: nullableStr(r.origin),
    tracked: typeof r.tracked === 'boolean' ? r.tracked : null,
    accepted: typeof r.accepted === 'boolean' ? r.accepted : null,
    progress_count: toNum(r.progress_count),
  };
}

/* Overview */

export function normalizeOverview(raw: unknown): import('./types').Overview {
  const o = rec(raw);
  const build = rec(o.build);
  const uptime = rec(o.uptime);
  const dataset = rec(o.dataset);
  const recorder = rec(o.recorder);
  const maintenance = rec(o.maintenance);
  const availability = rec(o.availability);
  const backup = o.last_backup && typeof o.last_backup === 'object' ? rec(o.last_backup) : null;
  const telemetryRaw = o.telemetry && typeof o.telemetry === 'object' ? rec(o.telemetry) : null;
  const telemetry: OverviewTelemetry | null = telemetryRaw
    ? {
        sampled_at_ms: toNum(telemetryRaw.sampled_at_ms),
        game_server_process: normalizeProcessSnapshot(telemetryRaw.game_server_process),
        blueprint_process: normalizeProcessSnapshot(telemetryRaw.blueprint_process),
        host: (() => {
          const h = rec(telemetryRaw.host);
          return {
            cpu_percent: toNum(h.cpu_percent),
            memory_used_mb: toNum(h.memory_used_mb),
            memory_total_mb: toNum(h.memory_total_mb),
            memory_percent: toNum(h.memory_percent),
          };
        })(),
        definitions: telemetryRaw.definitions && typeof telemetryRaw.definitions === 'object'
          ? Object.fromEntries(Object.entries(rec(telemetryRaw.definitions)).map(([k, v]) => [k, str(v)]))
          : undefined,
        unavailable: telemetryRaw.unavailable && typeof telemetryRaw.unavailable === 'object'
          ? Object.fromEntries(Object.entries(rec(telemetryRaw.unavailable)).map(([k, v]) => [k, Boolean(v)]))
          : undefined,
      }
    : null;
  const classCountsRaw = o.account_class_counts && typeof o.account_class_counts === 'object' ? rec(o.account_class_counts) : null;
  const classCounts = classCountsRaw
    ? {
        player: toNum(classCountsRaw.player) ?? 0,
        tester: toNum(classCountsRaw.tester) ?? 0,
        synthetic: toNum(classCountsRaw.synthetic) ?? 0,
        unknown: toNum(classCountsRaw.unknown) ?? 0,
      }
    : null;
  return {
    server_time_ms: toNum(o.server_time_ms) ?? Date.now(),
    environment: normalizeEnvironment(o.environment),
    build: {
      commit: str(build.commit),
      commit_short: str(build.commit_short),
      commit_source: str(build.commit_source),
      branch: str(build.branch),
      repo_head: str(build.repo_head),
      working_tree_dirty: typeof build.working_tree_dirty === 'boolean' ? build.working_tree_dirty : null,
      build_time_ms: toNum(build.build_time_ms) ?? undefined,
      client_version: str(build.client_version),
      dataset_version: str(build.dataset_version),
      binary_sha256: str(build.binary_sha256),
      verified_tag: str(build.verified_tag),
    },
    services: normalizeServices(o.services),
    online_players: toNum(o.online_players),
    online_source: str(o.online_source, 'unknown'),
    registered_accounts: toNum(o.registered_accounts) ?? 0,
    account_class_counts: classCounts,
    account_class_confidence: nullableStr(o.account_class_confidence),
    account_class_authoritative: typeof o.account_class_authoritative === 'boolean' ? o.account_class_authoritative : null,
    database_mode: Boolean(o.database_mode),
    database: o.database && typeof o.database === 'object'
      ? {
          mode: str(rec(o.database).mode, 'database'),
          accounts_view: nullableStr(rec(o.database).accounts_view) ?? undefined,
          online_view: nullableStr(rec(o.database).online_view) ?? undefined,
          note: nullableStr(rec(o.database).note) ?? undefined,
        }
      : null,
    uptime: { blueprint_seconds: toNum(uptime.blueprint_seconds) ?? 0, gateway_seconds: toNum(uptime.gateway_seconds) },
    cpu_percent: toNum(o.cpu_percent),
    memory_mb: toNum(o.memory_mb),
    metrics_sampled_at_ms: toNum(o.metrics_sampled_at_ms),
    telemetry,
    dataset: { files: toNum(dataset.files) ?? 0, task_count: toNum(dataset.task_count) ?? 0, source: str(dataset.source, 'unknown') },
    last_backup:
      backup && backup.name
        ? { name: str(backup.name), created_at_ms: toNum(backup.created_at_ms) ?? 0 }
        : null,
    recorder: {
      healthy: Boolean(recorder.healthy),
      capture_files: toNum(recorder.capture_files) ?? 0,
      latest_capture: recorder.latest_capture ?? null,
    },
    maintenance: { enabled: Boolean(maintenance.enabled), message: str(maintenance.message) },
    recent_audit: normalizeAuditEntries(o.recent_audit),
    recent_activity: asArray<unknown>(o.recent_activity).map((a) => {
      const r = rec(a);
      return { ts_ms: toNum(r.ts_ms) ?? 0, kind: str(r.kind, 'event'), message: str(r.message) };
    }),
    availability: {
      online_players: Boolean(availability.online_players),
      cpu_memory: Boolean(availability.cpu_memory),
      last_backup: Boolean(availability.last_backup),
      blueprint_metrics: typeof availability.blueprint_metrics === 'boolean' ? availability.blueprint_metrics : undefined,
      host_metrics: typeof availability.host_metrics === 'boolean' ? availability.host_metrics : undefined,
      game_server_metrics: typeof availability.game_server_metrics === 'boolean' ? availability.game_server_metrics : undefined,
    },
  };
}

/* Audit */

export function normalizeAuditEntries(raw: unknown): AuditEntry[] {
  return asArray<unknown>(raw)
    .map((e) => {
      const r = rec(e);
      return {
        id: idValue(r.id, ''),
        ts_ms: toNum(r.ts_ms) ?? 0,
        actor: str(r.actor, 'system'),
        role: str(r.role, '—'),
        action: str(r.action, '—'),
        target: r.target ?? null,
        result: str(r.result, '—'),
        detail: r.detail ?? null,
        correlation_id: r.correlation_id ?? null,
        source: nullableStr(r.source),
        actor_kind: nullableStr(r.actor_kind),
      } satisfies AuditEntry;
    })
    .filter((e) => e.action !== '—' || e.id !== '');
}

/* Players */

export function normalizePlayerSummary(raw: unknown): PlayerSummary {
  const r = rec(raw);
  const task = r.current_task && typeof r.current_task === 'object' ? rec(r.current_task) : null;
  return {
    account: str(r.account),
    uid: idOrNull(r.uid),
    online: Boolean(r.online),
    level: toNum(r.level),
    level_label: nullableStr(r.level_label),
    world_level: toNum(r.world_level),
    team_exp: toNum(r.team_exp),
    map_id: idOrNull(r.map_id),
    map_name: nullableStr(r.map_name),
    map_label: nullableStr(r.map_label),
    map_kind: nullableStr(r.map_kind),
    map_kind_label: nullableStr(r.map_kind_label),
    current_task: task
      ? {
          task_id: idValue(task.task_id),
          step_id: idOrNull(task.step_id),
          name: nullableStr(task.name),
          display_name: nullableStr(task.display_name),
          category: nullableStr(task.category),
          kind: nullableStr(task.kind),
          status: nullableStr(task.status),
          resolved: typeof task.resolved === 'boolean' ? task.resolved : null,
          objective: nullableStr(task.objective),
          objectives: Array.isArray(task.objectives) ? task.objectives.map((o) => text(o)).filter(Boolean) : null,
          step_idx: toNum(task.step_idx),
          progress_count: toNum(task.progress_count),
        }
      : null,
    current_task_name: nullableStr(r.current_task_name),
    current_task_status: nullableStr(r.current_task_status),
    current_task_objective: nullableStr(r.current_task_objective),
    active_task_name: nullableStr(r.active_task_name),
    active_task_id: idOrNull(r.active_task_id),
    active_quest: normalizeResolvedQuest(r.active_quest),
    quests_active_count: toNum(r.quests_active_count),
    completed_tasks: toNum(r.completed_tasks),
    roster_count: toNum(r.roster_count),
    modified_ms: toNum(r.modified_ms),
    synthetic: Boolean(r.synthetic),
    account_class: nullableStr(r.account_class),
    account_class_basis: nullableStr(r.account_class_basis),
    account_class_confidence: nullableStr(r.account_class_confidence),
    account_class_authoritative: typeof r.account_class_authoritative === 'boolean' ? r.account_class_authoritative : null,
  };
}

export function normalizePlayerList(raw: unknown): PlayerListResponse {
  const obj = rec(raw);
  const players = asArray<unknown>(obj.players ?? raw).map(normalizePlayerSummary);
  const rawCounts = obj.class_counts && typeof obj.class_counts === 'object' ? rec(obj.class_counts) : null;
  const classCounts = rawCounts
    ? {
        player: toNum(rawCounts.player) ?? 0,
        tester: toNum(rawCounts.tester) ?? 0,
        synthetic: toNum(rawCounts.synthetic) ?? 0,
        unknown: toNum(rawCounts.unknown) ?? 0,
      }
    : null;
  return {
    total: toNum(obj.total) ?? players.length,
    players,
    class_counts: classCounts,
    account_class_confidence: nullableStr(obj.account_class_confidence),
    account_class_authoritative: typeof obj.account_class_authoritative === 'boolean' ? obj.account_class_authoritative : null,
  };
}

export function normalizeTeam(team: unknown): PlayerTeamSlot[] {
  if (!team) return [];
  const list = Array.isArray(team) ? team : [team];
  return list
    .filter((t) => t && typeof t === 'object')
    .map((t) => {
      const r = rec(t);
      return {
        slot: idValue(r.slot, '—'),
        members: asArray<unknown>(r.members).map((m) => {
          const mr = rec(m);
          return {
            inst_id: idString(mr.inst_id, '—'),
            character_id: idString(mr.character_id, '—'),
            name: nullableStr(mr.name),
            gems: asArray<unknown>(mr.gems).map((g) => {
              const gr = rec(g);
              return { slot: idValue(gr.slot, '—'), item_id: idString(gr.item_id, '—'), state: gr.state ?? null };
            }),
          };
        }),
      };
    });
}

export function normalizePlayerDetail(raw: unknown): PlayerDetail {
  const r = rec(raw);
  const questsRaw = r.quests && typeof r.quests === 'object' ? rec(r.quests) : null;
  const main = questsRaw?.main && typeof questsRaw.main === 'object' ? rec(questsRaw.main) : null;
  const mailRaw = r.mail && typeof r.mail === 'object' ? rec(r.mail) : null;
  const reactorRaw = r.reactor && typeof r.reactor === 'object' ? rec(r.reactor) : null;
  return {
    account: str(r.account),
    account_class: nullableStr(r.account_class),
    account_class_basis: nullableStr(r.account_class_basis),
    account_class_confidence: nullableStr(r.account_class_confidence),
    account_class_authoritative: typeof r.account_class_authoritative === 'boolean' ? r.account_class_authoritative : null,
    uid: idOrNull(r.uid),
    online: Boolean(r.online),
    level: toNum(r.level),
    level_label: nullableStr(r.level_label),
    world_level: toNum(r.world_level),
    world_level_label: nullableStr(r.world_level_label),
    team_exp: toNum(r.team_exp),
    team_exp_label: nullableStr(r.team_exp_label),
    map_id: idOrNull(r.map_id),
    map_name: nullableStr(r.map_name),
    map_label: nullableStr(r.map_label),
    map_kind: nullableStr(r.map_kind),
    map_kind_label: nullableStr(r.map_kind_label),
    location: normalizeLocation(r.location),
    active_task_name: nullableStr(r.active_task_name),
    current_task_name: nullableStr(r.current_task_name),
    current_task_status: nullableStr(r.current_task_status),
    stamina: toNum(r.stamina),
    stamina_label: nullableStr(r.stamina_label),
    characters: r.characters === undefined || r.characters === null ? null : asArray<unknown>(r.characters).map((c) => {
      const cr = rec(c);
      return {
        inst_id: idString(cr.inst_id, '—'),
        character_id: idString(cr.character_id, '—'),
        name: nullableStr(cr.name),
        icon_url: nullableStr(cr.icon_url),
        level: toNum(cr.level),
        break_level: toNum(cr.break_level),
        motive_uniq_id: idStringOrNull(cr.motive_uniq_id),
        motive: normalizeResolvedEquipment(cr.motive),
        equipment: asArray<unknown>(cr.equipment)
          .map(normalizeResolvedEquipment)
          .filter((e): e is ResolvedEquipment => e !== null),
        skin_id: idStringOrNull(cr.skin_id),
      };
    }),
    roster: r.roster === undefined || r.roster === null ? null : asArray<unknown>(r.roster).map((v) => idString(v)),
    wallet:
      r.wallet === undefined || r.wallet === null
        ? null
        : asArray<unknown>(r.wallet).map((w) => {
            const wr = rec(w);
            return {
              money_type: idValue(wr.money_type, '—'),
              amount: toNum(wr.amount) ?? 0,
              name: nullableStr(wr.name),
              display_name: nullableStr(wr.display_name),
              resolved: typeof wr.resolved === 'boolean' ? wr.resolved : null,
              item_id: idOrNull(wr.item_id),
              icon_url: nullableStr(wr.icon_url),
              icon_atlas_path: nullableStr(wr.icon_atlas_path),
              premium: typeof wr.premium === 'boolean' ? wr.premium : null,
              source: nullableStr(wr.source),
            };
          }),
    currency_catalog:
      r.currency_catalog === undefined || r.currency_catalog === null
        ? null
        : asArray<unknown>(r.currency_catalog).map((c) => {
            const cr = rec(c);
            return {
              money_type: idValue(cr.money_type, '—'),
              name: nullableStr(cr.name),
              display_name: nullableStr(cr.display_name) ?? `Money type ${text(cr.money_type)}`,
              resolved: Boolean(cr.resolved),
              item_id: idOrNull(cr.item_id),
              icon_url: nullableStr(cr.icon_url),
              premium: Boolean(cr.premium),
              source: nullableStr(cr.source),
            };
          }),
    inventory:
      r.inventory === undefined || r.inventory === null
        ? null
        : asArray<unknown>(r.inventory).map((i) => {
            const ir = rec(i);
            return {
              item_id: idString(ir.item_id, '—'),
              count: toNum(ir.count) ?? 0,
              name: nullableStr(ir.name),
              category: nullableStr(ir.category),
              icon_url: nullableStr(ir.icon_url),
              rarity: toNum(ir.rarity),
            };
          }),
    quests: questsRaw
      ? {
          main: main ? normalizeResolvedQuest(main) : null,
          accepted_tasks: questsRaw.accepted_tasks ?? null,
          accepted_quests: asArray<unknown>(questsRaw.accepted_quests).map(normalizeResolvedQuest).filter((q): q is ResolvedQuest => q !== null),
          side_tasks_active: asArray<unknown>(questsRaw.side_tasks_active).map((t) => {
            const tr = rec(t);
            return {
              task_id: idValue(tr.task_id, '—'),
              step_id: idOrNull(tr.step_id),
              step_idx: toNum(tr.step_idx),
              name: nullableStr(tr.name),
              display_name: nullableStr(tr.display_name),
              resolved: typeof tr.resolved === 'boolean' ? tr.resolved : null,
              category: nullableStr(tr.category),
              kind: nullableStr(tr.kind),
              objective: nullableStr(tr.objective),
              objectives: Array.isArray(tr.objectives) ? tr.objectives.map((o) => text(o)).filter(Boolean) : null,
              area: nullableStr(tr.area),
              hidden: Boolean(tr.hidden),
              tracked: typeof tr.tracked === 'boolean' ? tr.tracked : null,
              accepted: typeof tr.accepted === 'boolean' ? tr.accepted : null,
              status: nullableStr(tr.status),
            };
          }),
          active_quests: asArray<unknown>(questsRaw.active_quests).map(normalizeResolvedQuest).filter((q): q is ResolvedQuest => q !== null),
          primary_active: normalizeResolvedQuest(questsRaw.primary_active),
          tracked_quests: asArray<unknown>(questsRaw.tracked_quests).map(normalizeResolvedQuest).filter((q): q is ResolvedQuest => q !== null),
          completed_count: toNum(questsRaw.completed_count),
          tracked_tasks: questsRaw.tracked_tasks ?? null,
        }
      : null,
    terminology: r.terminology && typeof r.terminology === 'object'
      ? Object.fromEntries(
          Object.entries(rec(r.terminology)).map(([k, v]) => {
            const tv = rec(v);
            return [k, { label: str(tv.label), source: nullableStr(tv.source), verified: Boolean(tv.verified) }];
          }),
        )
      : null,
    metadata: r.metadata && typeof r.metadata === 'object'
      ? {
          loaded: Boolean(rec(r.metadata).loaded),
          schema: toNum(rec(r.metadata).schema),
          coverage: rec(r.metadata).coverage ?? null,
        }
      : null,
    team: r.team ?? null,
    reactor: reactorRaw
      ? {
          gems: asArray<unknown>(reactorRaw.gems).map((g) => {
            const gr = rec(g);
            return { inst_id: idString(gr.inst_id, '—'), slot: idValue(gr.slot, '—'), item_id: idString(gr.item_id, '—'), state: gr.state ?? null };
          }),
        }
      : null,
    mail: mailRaw
      ? {
          claimed_ids: asArray<unknown>(mailRaw.claimed_ids).map((v) => idValue(v)),
          deleted_ids: asArray<unknown>(mailRaw.deleted_ids).map((v) => idValue(v)),
          admin_mails: asArray<unknown>(mailRaw.admin_mails).map((m) => {
            const mr = rec(m);
            return {
              mail_id: idValue(mr.mail_id, '—'),
              subject: str(mr.subject),
              claimed: Boolean(mr.claimed),
              delivered_at_ms: toNum(mr.delivered_at_ms),
            };
          }),
        }
      : null,
    files:
      r.files === undefined || r.files === null
        ? null
        : asArray<unknown>(r.files).map((f) => {
            const fr = rec(f);
            return { name: str(fr.name), size: toNum(fr.size) ?? 0, modified_ms: toNum(fr.modified_ms) };
          }),
  };
}

/* Catalog */

export function normalizeCatalogItem(raw: unknown): CatalogItem {
  const r = rec(raw);
  return {
    id: idValue(r.id, ''),
    name: str(r.name, ''),
    category: str(r.category, 'uncategorized'),
    rarity: toNum(r.rarity),
    show_type: toNum(r.show_type),
    use_type: toNum(r.use_type),
    icon_url: nullableStr(r.icon_url),
    description: nullableStr(r.description),
    hold_limit: toNum(r.hold_limit),
    provenance: r.provenance ?? null,
  };
}

export function normalizeCatalogMeta(raw: unknown): CatalogMeta {
  const r = rec(raw);
  const prov = r.provenance && typeof r.provenance === 'object' ? rec(r.provenance) : null;
  return {
    categories: asArray<unknown>(r.categories).map((c) => {
      const cr = rec(c);
      return { id: str(cr.id), label: str(cr.label, str(cr.id)), count: toNum(cr.count) ?? 0 };
    }),
    rarities: asArray<unknown>(r.rarities)
      .map((v) => toNum(v))
      .filter((v): v is number => v !== null),
    total: toNum(r.total) ?? 0,
    provenance: prov
      ? {
          source: str(prov.source, 'unknown'),
          generated_at_ms: toNum(prov.generated_at_ms) ?? 0,
          assets_extracted: Boolean(prov.assets_extracted),
          notes: asArray<unknown>(prov.notes).map((n) => text(n)).filter(Boolean),
        }
      : null,
  };
}

export function normalizeCatalogPage(raw: unknown): CatalogPage {
  const r = rec(raw);
  const items = asArray<unknown>(r.items ?? raw)
    .map(normalizeCatalogItem)
    .filter((i) => i.id !== '' || i.name !== '');
  return { total: toNum(r.total) ?? items.length, items };
}

export function normalizeCatalogItemDetail(raw: unknown): CatalogItemDetail {
  const item = normalizeCatalogItem(raw);
  const r = rec(raw);
  return {
    ...item,
    fields: r.fields ?? null,
    related: asArray<unknown>(r.related).map((rel) => {
      const rr = rec(rel);
      return { id: idValue(rr.id, ''), name: str(rr.name), category: str(rr.category) };
    }).filter((rel) => rel.id !== '' || rel.name !== ''),
    provenance: r.provenance ?? null,
  };
}

/* Mail */

export function normalizeMailPreview(raw: unknown): MailPreview {
  const r = rec(raw);
  return {
    recipient_count: toNum(r.recipient_count) ?? 0,
    recipients: asArray<unknown>(r.recipients).map((v) => text(v)),
    attachments_resolved: asArray<unknown>(r.attachments_resolved).map((a) => {
      const ar = rec(a);
      return {
        item_id: idValue(ar.item_id, ''),
        name: nullableStr(ar.name),
        category: nullableStr(ar.category),
        count: toNum(ar.count) ?? 0,
      };
    }),
    errors: asArray<unknown>(r.errors).map((e) => text(e)).filter(Boolean),
  };
}

export function normalizeMailSend(raw: unknown): MailSendResponse {
  const r = rec(raw);
  return {
    batch_id: str(r.batch_id),
    sent_to: toNum(r.sent_to) ?? 0,
    mail_ids: asArray<unknown>(r.mail_ids).map((v) => idValue(v)),
    sent_at_ms: toNum(r.sent_at_ms) ?? 0,
  };
}

export function normalizeDeliveries(raw: unknown): MailDelivery[] {
  const obj = rec(raw);
  const list = Array.isArray(raw) ? raw : asArray<unknown>(obj.deliveries);
  return list
    .map((d) => {
      const r = rec(d);
      return {
        batch_id: str(r.batch_id),
        created_at_ms: toNum(r.created_at_ms) ?? 0,
        created_by: str(r.created_by),
        subject: str(r.subject),
        body: str(r.body),
        recipients: asArray<unknown>(r.recipients).map((v) => text(v)),
        recipient_count: toNum(r.recipient_count) ?? asArray<unknown>(r.recipients).length,
        attachments: asArray<unknown>(r.attachments).map((a) => {
          const ar = rec(a);
          return { item_id: idValue(ar.item_id, ''), count: toNum(ar.count) ?? 0, name: nullableStr(ar.name) };
        }),
        expires_at_ms: toNum(r.expires_at_ms),
        claims: asArray<unknown>(r.claims).map((c) => {
          const cr = rec(c);
          return { account: str(cr.account), mail_id: idValue(cr.mail_id, '—'), claimed: Boolean(cr.claimed), deleted: Boolean(cr.deleted) };
        }),
      } satisfies MailDelivery;
    })
    .filter((d) => d.batch_id !== '' || d.subject !== '');
}

/* Reward policy */

function sanitizeAttachments(raw: unknown): { item_id: Id; count: number }[] {
  return asArray<unknown>(raw)
    .map((a) => {
      const r = rec(a);
      return { item_id: idValue(r.item_id, ''), count: toNum(r.count) ?? 1 };
    })
    .filter((a) => a.item_id !== '' && text(a.item_id) !== '');
}

export function normalizeSourceRule(raw: unknown): RewardSourceRule {
  const r = rec(raw);
  const mult = toNum(r.multiplier);
  return {
    multiplier: mult,
    additions: sanitizeAttachments(r.additions),
    removals: asArray<unknown>(r.removals).map((v) => idValue(v, '')).filter((v) => v !== ''),
    replacements: asArray<unknown>(r.replacements)
      .map((x) => {
        const xr = rec(x);
        return { from_item_id: idValue(xr.from_item_id, ''), to_item_id: idValue(xr.to_item_id, ''), count: toNum(xr.count) ?? 1 };
      })
      .filter((x) => x.from_item_id !== '' && x.to_item_id !== ''),
  };
}

export function hasPolicyShape(raw: unknown): boolean {
  const o = rec(raw);
  return Boolean(rec(o.global).item_multiplier !== undefined || (o.policy && rec(o.policy).global));
}

export function normalizePolicy(raw: unknown): RewardPolicy {
  const outer = rec(raw);
  const r = outer.policy && typeof outer.policy === 'object' ? rec(outer.policy) : outer;
  const global = rec(r.global);
  const limits = rec(r.limits);
  const categories: Record<string, number> = {};
  const catRaw = rec(r.categories);
  for (const [key, value] of Object.entries(catRaw)) {
    const n = toNum(value);
    if (n !== null) categories[key] = n;
  }
  const sources: Record<string, RewardSourceRule> = {};
  const srcRaw = rec(r.sources);
  for (const [key, value] of Object.entries(srcRaw)) {
    if (key !== '') sources[key] = normalizeSourceRule(value);
  }
  const protectedIds = asArray<unknown>(r.protected_item_ids)
    .map((v) => idOrNull(v))
    .filter((v): v is Id => v !== null);
  return {
    version: toNum(r.version ?? outer.version) ?? 0,
    updated_at_ms: toNum(r.updated_at_ms ?? outer.updated_at_ms) ?? 0,
    global: {
      item_multiplier: toNum(global.item_multiplier) ?? 1,
      currency_multiplier: toNum(global.currency_multiplier) ?? 1,
      exp_multiplier: toNum(global.exp_multiplier) ?? 1,
    },
    categories,
    sources,
    protected_item_ids: protectedIds,
    limits: { max_multiplier: toNum(limits.max_multiplier) ?? 10000 },
  };
}

export function normalizeRewardPreview(raw: unknown): RewardPreview {
  const r = rec(raw);
  return {
    original: sanitizeAttachments(r.original),
    effective_multiplier: toNum(r.effective_multiplier) ?? 1,
    per_item: asArray<unknown>(r.per_item).map((p) => {
      const pr = rec(p);
      return {
        item_id: idValue(pr.item_id, ''),
        original_count: toNum(pr.original_count) ?? 0,
        final_count: toNum(pr.final_count) ?? 0,
        protected: Boolean(pr.protected),
        action: pr.action ?? null,
      };
    }),
    additions: sanitizeAttachments(r.additions),
    removals: asArray<unknown>(r.removals).map((v) => idValue(v, '')).filter((v) => v !== ''),
    replacements: asArray<unknown>(r.replacements).map((x) => {
      const xr = rec(x);
      return { from_item_id: idValue(xr.from_item_id, ''), to_item_id: idValue(xr.to_item_id, ''), count: toNum(xr.count) ?? 1 };
    }),
    final: sanitizeAttachments(r.final ?? r.final_rewards),
    policy_version: toNum(r.policy_version) ?? 0,
    warnings: asArray<unknown>(r.warnings).map((w) => text(w)).filter(Boolean),
  };
}

/* Economy */

export function normalizeProfile(raw: unknown): EconomyProfile {
  const r = rec(raw);
  const fields = r.fields && typeof r.fields === 'object' && !Array.isArray(r.fields) ? (r.fields as Record<string, unknown>) : {};
  return {
    id: str(r.id),
    name: str(r.name, '(unnamed profile)'),
    version: toNum(r.version) ?? 1,
    description: str(r.description),
    is_default: Boolean(r.is_default),
    created_at_ms: toNum(r.created_at_ms),
    activated_at_ms: toNum(r.activated_at_ms),
    fields,
    applied_fields: asArray<unknown>(r.applied_fields).map((v) => text(v)).filter(Boolean),
    unsupported_fields: asArray<unknown>(r.unsupported_fields)
      .map((u) => {
        const ur = rec(u);
        return { field: text(ur.field), reason: text(ur.reason) };
      })
      .filter((u) => u.field !== ''),
  };
}

export function normalizeProfiles(raw: unknown): EconomyProfilesResponse {
  const r = rec(raw);
  const list = Array.isArray(raw) ? raw : asArray<unknown>(r.profiles);
  const profiles = list.map(normalizeProfile).filter((p) => p.id !== '' || p.name !== '');
  const active = r.active_profile_id;
  return {
    active_profile_id: typeof active === 'string' && active !== '' ? active : null,
    profiles,
  };
}

/* Quest inspector */

export function normalizeQuestInspect(raw: unknown): import('./types').QuestInspect {
  const r = rec(raw);
  const mt = r.main_task && typeof r.main_task === 'object' ? rec(r.main_task) : null;
  const mainTaskId = mt ? idOrNull(mt.task_id) : null;
  // task_id == 0 means "no task cursor" in the player save (api_quests.rs).
  const hasTask = Boolean(mt && mainTaskId !== null && text(mainTaskId) !== '0' && text(mainTaskId) !== '');
  const action = r.action && typeof r.action === 'object' ? rec(r.action) : null;
  const questsRaw = r.quests && typeof r.quests === 'object' ? rec(r.quests) : null;
  return {
    account: str(r.account),
    main_task: hasTask && mt
      ? {
          task_id: mainTaskId as Id,
          name: nullableStr(mt.name),
          display_name: nullableStr(mt.display_name),
          resolved: typeof mt.resolved === 'boolean' ? mt.resolved : null,
          category: nullableStr(mt.category),
          category_id: toNum(mt.category_id),
          kind: nullableStr(mt.kind),
          description: nullableStr(mt.description),
          subtitle: nullableStr(mt.subtitle),
          area: nullableStr(mt.area),
          set_name: nullableStr(mt.set_name),
          set_title: nullableStr(mt.set_title),
          hidden: Boolean(mt.hidden),
          source: nullableStr(mt.source),
          status: nullableStr(mt.status),
          is_active: typeof mt.is_active === 'boolean' ? mt.is_active : null,
          step_id: idOrNull(mt.step_id),
          step_idx: toNum(mt.step_idx),
          step_index: toNum(mt.step_index),
          total_steps: toNum(mt.total_steps),
          objective: nullableStr(mt.objective),
          objectives: Array.isArray(mt.objectives) ? mt.objectives.map((o) => text(o)).filter(Boolean) : null,
          unresolved_actions: toNum(mt.unresolved_actions),
          objective_resolved: typeof mt.objective_resolved === 'boolean' ? mt.objective_resolved : null,
        }
      : null,
    quest: normalizeResolvedQuest(r.quest),
    primary_selection:
      r.primary_selection && typeof r.primary_selection === 'object'
        ? {
            category: str(rec(r.primary_selection).category, 'none'),
            reason: str(rec(r.primary_selection).reason),
            task_id: idOrNull(rec(r.primary_selection).task_id),
            step_idx: toNum(rec(r.primary_selection).step_idx),
            priority_order: asArray<unknown>(rec(r.primary_selection).priority_order).map((x) => text(x)).filter(Boolean),
          }
        : null,
    persisted_pointer:
      r.persisted_pointer && typeof r.persisted_pointer === 'object'
        ? {
            task_id: idOrNull(rec(r.persisted_pointer).task_id),
            step_idx: toNum(rec(r.persisted_pointer).step_idx),
            completed: Boolean(rec(r.persisted_pointer).completed),
          }
        : null,
    quests: questsRaw
      ? {
          main: normalizeResolvedQuest(questsRaw.main),
          tracked: asArray<unknown>(questsRaw.tracked).map(normalizeResolvedQuest).filter((q): q is ResolvedQuest => q !== null),
          accepted: asArray<unknown>(questsRaw.accepted).map(normalizeResolvedQuest).filter((q): q is ResolvedQuest => q !== null),
          active: asArray<unknown>(questsRaw.active).map(normalizeResolvedQuest).filter((q): q is ResolvedQuest => q !== null),
          active_side_tasks: asArray<unknown>(questsRaw.active_side_tasks).map(normalizeResolvedQuest).filter((q): q is ResolvedQuest => q !== null),
          completed_count: toNum(questsRaw.completed_count),
          primary_active: normalizeResolvedQuest(questsRaw.primary_active),
        }
      : null,
    action: action
      ? {
          action_id: idOrNull(action.action_id),
          description: nullableStr(action.description),
          resolved: typeof action.resolved === 'boolean' ? action.resolved : null,
          target_type: idOrNull(action.target_type),
          server_target_type: idOrNull(action.server_target_type),
          params: action.params ?? null,
        }
      : null,
    conditions: asArray<unknown>(r.conditions).map((c) => {
      const cr = rec(c);
      return { kind: str(cr.kind, 'condition'), status: str(cr.status, 'unknown'), detail: cr.detail ?? null };
    }),
    // dependencies is task.def.next: always an array from the backend ([] when none).
    dependencies: Array.isArray(r.dependencies) ? r.dependencies : r.dependencies ?? [],
    map_id: idOrNull(r.map_id),
    map_name: nullableStr(r.map_name),
    location: normalizeLocation(r.location),
    temp_team: r.temp_team ?? null,
    blockers: asArray<unknown>(r.blockers).map((b) => text(b)).filter(Boolean),
    actions: asArray<unknown>(r.actions).map((a) => {
      const ar = rec(a);
      return {
        action_id: idValue(ar.action_id, '—'),
        description: nullableStr(ar.description),
        resolved: typeof ar.resolved === 'boolean' ? ar.resolved : null,
        target_type: idOrNull(ar.target_type),
        necessary: Boolean(ar.necessary),
        status: str(ar.status, 'unknown'),
      };
    }),
    metadata: r.metadata && typeof r.metadata === 'object'
      ? { loaded: Boolean(rec(r.metadata).loaded), schema: toNum(rec(r.metadata).schema), coverage: rec(r.metadata).coverage ?? null }
      : null,
    exported_at_ms: toNum(r.exported_at_ms) ?? Date.now(),
  };
}

/* Clockwork */

export function normalizeLogs(raw: unknown): LogsResponse {
  const r = rec(raw);
  const entries = asArray<unknown>(Array.isArray(raw) ? raw : r.entries).map((e) => {
    const er = rec(e);
    return {
      ts: (er.ts as number | string | null | undefined) ?? null,
      service: str(er.service, 'unknown'),
      severity: str(er.severity, 'info'),
      line: str(er.line),
    } satisfies LogEntry;
  });
  return { entries, total: toNum(r.total) ?? entries.length, truncated: Boolean(r.truncated) };
}

export function normalizeMonitorStatus(raw: unknown): MonitorStatus {
  const r = rec(raw);
  const system = rec(r.system);
  const logs: Record<string, number | null> = {};
  for (const [k, v] of Object.entries(rec(r.logs))) logs[k] = toNum(v);
  return {
    services: normalizeServices(r.services),
    system: {
      cpu_percent: toNum(system.cpu_percent),
      memory_mb: toNum(system.memory_mb),
      process_uptime_s: toNum(system.process_uptime_s),
      sampled_at_ms: toNum(system.sampled_at_ms),
      game_process: normalizeProcessSnapshot(system.game_process),
      blueprint_process: normalizeProcessSnapshot(system.blueprint_process),
      host_cpu_percent: toNum(system.host_cpu_percent),
      host_memory_used_mb: toNum(system.host_memory_used_mb),
      host_memory_total_mb: toNum(system.host_memory_total_mb),
      host_memory_percent: toNum(system.host_memory_percent),
    },
    logs,
    updated_at_ms: toNum(r.updated_at_ms) ?? Date.now(),
  };
}

/**
 * GET /api/monitor/history — only real samples are kept. Any missing measurement
 * stays null (rendered as a gap in charts), never zero or interpolated.
 */
export function normalizeMonitorHistory(raw: unknown): MonitorHistory {
  const r = rec(raw);
  const samples: MonitorHistorySample[] = asArray<unknown>(r.samples)
    .map((s) => {
      const sr = rec(s);
      const ts = toNum(sr.ts_ms);
      if (ts === null) return null;
      return {
        ts_ms: ts,
        cpu_percent: toNum(sr.cpu_percent),
        memory_mb: toNum(sr.memory_mb),
        online_players: toNum(sr.online_players),
        gateway_latency_ms: toNum(sr.gateway_latency_ms),
        gateway_listening: typeof sr.gateway_listening === 'boolean' ? sr.gateway_listening : null,
        game_pid: toNum(sr.game_pid),
        blueprint_cpu_percent: toNum(sr.blueprint_cpu_percent),
        blueprint_memory_mb: toNum(sr.blueprint_memory_mb),
        host_cpu_percent: toNum(sr.host_cpu_percent),
        host_memory_used_mb: toNum(sr.host_memory_used_mb),
        host_memory_total_mb: toNum(sr.host_memory_total_mb),
      } satisfies MonitorHistorySample;
    })
    .filter((s): s is MonitorHistorySample => s !== null)
    .sort((a, b) => a.ts_ms - b.ts_ms);
  const generated = toNum(r.generated_at_ms) ?? Date.now();
  return {
    samples,
    interval_seconds: toNum(r.interval_seconds) ?? 15,
    retention_minutes: toNum(r.retention_minutes) ?? 60,
    generated_at_ms: generated,
    notes: asArray<unknown>(r.notes).map((n) => str(n)).filter(Boolean),
    last_valid: r.last_valid && typeof r.last_valid === 'object'
      ? Object.fromEntries(Object.entries(rec(r.last_valid)).map(([k, v]) => [k, toNum(v)]))
      : null,
    definitions: r.definitions && typeof r.definitions === 'object'
      ? Object.fromEntries(Object.entries(rec(r.definitions)).map(([k, v]) => [k, str(v)]))
      : null,
  };
}

/* Archive */

export function normalizeCheckpoints(raw: unknown): CheckpointSummary[] {
  const r = rec(raw);
  const list = Array.isArray(raw) ? raw : asArray<unknown>(r.checkpoints);
  return list
    .map((c) => {
      const cr = rec(c);
      return {
        name: str(cr.name),
        kind: nullableStr(cr.kind),
        protected: Boolean(cr.protected),
        files: toNum(cr.files) ?? 0,
        size_bytes: toNum(cr.size_bytes) ?? 0,
        created_ms: toNum(cr.created_ms),
        task_id: idOrNull(cr.task_id),
        step_idx: toNum(cr.step_idx),
      } satisfies CheckpointSummary;
    })
    .filter((c) => c.name !== '');
}

export function normalizeCheckpointDetail(raw: unknown): CheckpointDetail {
  const r = rec(raw);
  return {
    name: str(r.name),
    protected: Boolean(r.protected),
    manifest: r.manifest ?? null,
    files: asArray<unknown>(r.files).map((f) => {
      const fr = rec(f);
      return { name: str(fr.name), size_bytes: toNum(fr.size_bytes) ?? 0, sha256: str(fr.sha256) };
    }),
  };
}

export function normalizeVerify(raw: unknown): VerifyResult {
  const r = rec(raw);
  return { ok: Boolean(r.ok), mismatches: asArray<unknown>(r.mismatches) };
}

export function normalizeCloneResult(raw: unknown): CloneResult {
  const r = rec(raw);
  return {
    ok: Boolean(r.ok),
    checkpoint: str(r.checkpoint),
    source_account: str(r.source_account),
    target_account: str(r.target_account),
    files_cloned: toNum(r.files_cloned) ?? 0,
    files: asArray<unknown>(r.files).map((f) => text(f)).filter(Boolean),
    pre_checkpoint: nullableStr(r.pre_checkpoint),
  };
}

export function normalizeRestoreResult(raw: unknown): RestoreResult {
  const r = rec(raw);
  return {
    ok: Boolean(r.ok),
    checkpoint: str(r.checkpoint),
    account: str(r.account),
    restored_files: toNum(r.restored_files) ?? 0,
    pre_restore_checkpoint: nullableStr(r.pre_restore_checkpoint),
  };
}

/* Foundry */

export function normalizeFoundrySummary(raw: unknown): FoundrySummary {
  const r = rec(raw);
  return {
    commit: str(r.commit),
    branch: str(r.branch),
    datasets: asArray<unknown>(r.datasets).map((d) => {
      const dr = rec(d);
      return { name: str(dr.name), size_bytes: toNum(dr.size_bytes) ?? 0, sha256: nullableStr(dr.sha256) } satisfies FoundryDataset;
    }),
    compat: r.compat ?? null,
    recordings: asArray<unknown>(r.recordings).map((x) => {
      const xr = rec(x);
      return {
        name: str(xr.name),
        kind: str(xr.kind, 'recording'),
        size_bytes: toNum(xr.size_bytes) ?? 0,
        modified_ms: toNum(xr.modified_ms),
      } satisfies FoundryRecording;
    }),
    blockers: asArray<unknown>(r.blockers).map(normalizeBlocker).filter((b) => b.note !== '' || b.system !== '' || b.severity !== ''),
    docs: asArray<unknown>(r.docs).map((d) => text(d)).filter(Boolean),
  };
}

function normalizeBlocker(row: unknown): FoundryBlocker {
  if (Array.isArray(row)) {
    const cells = row.map((c) => text(c).trim());
    return { severity: cells[0] ?? '', system: cells[1] ?? '', affected: cells[2] ?? '', note: cells.slice(3).join(' · ') };
  }
  if (typeof row === 'string') return { severity: '', system: '', affected: '', note: row };
  const r = rec(row);
  return {
    severity: str(r.severity ?? r.level ?? r.status),
    system: str(r.system ?? r.area ?? r.component),
    affected: str(r.affected ?? r.scope ?? r.impact),
    note: text(r.note ?? r.detail ?? r.description ?? r.summary),
  };
}

export function pickBlockers(raw: unknown, fallback: FoundryBlocker[] | undefined): FoundryBlocker[] {
  let list: unknown[] | null = null;
  if (Array.isArray(raw)) list = raw;
  else if (raw && typeof raw === 'object') {
    for (const key of ['blockers', 'rows', 'entries', 'items']) {
      const v = (raw as Rec)[key];
      if (Array.isArray(v)) {
        list = v;
        break;
      }
    }
  }
  if (list && list.length > 0) {
    return list.map(normalizeBlocker).filter((b) => b.note !== '' || b.system !== '' || b.severity !== '' || b.affected !== '');
  }
  return fallback ?? [];
}

export function pickRecordings(raw: unknown, fallback: FoundryRecording[] | undefined): FoundryRecording[] {
  let list: unknown[] | null = null;
  if (Array.isArray(raw)) list = raw;
  else if (raw && typeof raw === 'object') {
    const v = (raw as Rec).recordings;
    if (Array.isArray(v)) list = v;
  }
  if (list && list.length > 0) {
    return list.map((x) => {
      const xr = rec(x);
      return { name: str(xr.name), kind: str(xr.kind, 'recording'), size_bytes: toNum(xr.size_bytes) ?? 0, modified_ms: toNum(xr.modified_ms) };
    });
  }
  return fallback ?? [];
}

/* Services & builds */

export function normalizeBuilds(raw: unknown): BuildsInfo {
  const r = rec(raw);
  return {
    current_binary_sha256: str(r.current_binary_sha256),
    verified_baseline_binary_sha256: str(r.verified_baseline_binary_sha256),
    verified_tag: str(r.verified_tag),
    available_binaries: asArray<unknown>(r.available_binaries).map((b) => {
      const br = rec(b);
      return { path: str(br.path), sha256: str(br.sha256), modified_ms: toNum(br.modified_ms) };
    }),
    deployment_supported: Boolean(r.deployment_supported),
    note: str(r.note),
  };
}

/* Admins */

export function normalizeAdmins(raw: unknown): AdminSummary[] {
  const r = rec(raw);
  const list = Array.isArray(raw) ? raw : asArray<unknown>(r.admins);
  return list
    .map((a) => {
      const ar = rec(a);
      const role = str(ar.role, 'readonly');
      return {
        username: str(ar.username),
        role: (['owner', 'admin', 'gm', 'readonly'].includes(role) ? role : 'readonly') as AdminSummary['role'],
        created_at_ms: toNum(ar.created_at_ms),
        last_login_ms: toNum(ar.last_login_ms),
      } satisfies AdminSummary;
    })
    .filter((a) => a.username !== '');
}

export function normalizeAdminsResponse(raw: unknown): AdminsResponse {
  return { admins: normalizeAdmins(raw) };
}

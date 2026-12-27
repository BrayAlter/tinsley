// Defensive normalisers for API payloads. They keep the UI stable when optional
// fields are missing and never invent values — absent data stays null / empty.

import { FALLBACK_ENVIRONMENT } from './types';
import { asArray, text, toNum } from './format';
import type {
  AdminSummary,
  AdminsResponse,
  AuditEntry,
  BuildsInfo,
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
  RestoreResult,
  ServiceStatus,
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
  if (typeof value === 'number' && Number.isFinite(value)) return value;
  if (typeof value === 'string' && value !== '') return value;
  return null;
}

function idValue(value: unknown, fallback: Id = '—'): Id {
  return idOrNull(value) ?? fallback;
}

/* Capabilities */

export function normalizeCapabilities(raw: unknown): Feature[] {
  const obj = rec(raw);
  return asArray<unknown>(obj.features ?? raw)
    .map((f) => {
      const r = rec(f);
      const status = str(r.status, 'unavailable');
      return {
        id: str(r.id),
        label: str(r.label, str(r.id)),
        status: (['implemented', 'partial', 'unavailable', 'evidence_blocked'].includes(status) ? status : 'unavailable') as Feature['status'],
        note: str(r.note),
      };
    })
    .filter((f) => f.id !== '' || f.label !== '');
}

export function normalizeCapabilitiesResponse(raw: unknown): CapabilitiesResponse {
  return { features: normalizeCapabilities(raw) };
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
  return {
    initialized: Boolean(o.initialized),
    product: str(o.product),
    tagline: str(o.tagline),
    environment: normalizeEnvironment(o.environment),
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
  return {
    server_time_ms: toNum(o.server_time_ms) ?? Date.now(),
    environment: normalizeEnvironment(o.environment),
    build: {
      commit: str(build.commit),
      branch: str(build.branch),
      client_version: str(build.client_version),
      dataset_version: str(build.dataset_version),
      binary_sha256: str(build.binary_sha256),
      verified_tag: str(build.verified_tag),
    },
    services: normalizeServices(o.services),
    online_players: toNum(o.online_players),
    online_source: str(o.online_source, 'unknown'),
    registered_accounts: toNum(o.registered_accounts) ?? 0,
    uptime: { blueprint_seconds: toNum(uptime.blueprint_seconds) ?? 0, gateway_seconds: toNum(uptime.gateway_seconds) },
    cpu_percent: toNum(o.cpu_percent),
    memory_mb: toNum(o.memory_mb),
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
    world_level: toNum(r.world_level),
    team_exp: toNum(r.team_exp),
    map_id: idOrNull(r.map_id),
    current_task: task ? { task_id: idValue(task.task_id), step_id: idValue(task.step_id) } : null,
    completed_tasks: toNum(r.completed_tasks),
    roster_count: toNum(r.roster_count),
    modified_ms: toNum(r.modified_ms),
    synthetic: Boolean(r.synthetic),
  };
}

export function normalizePlayerList(raw: unknown): PlayerListResponse {
  const obj = rec(raw);
  const players = asArray<unknown>(obj.players ?? raw).map(normalizePlayerSummary);
  return { total: toNum(obj.total) ?? players.length, players };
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
            inst_id: idValue(mr.inst_id, '—'),
            character_id: idValue(mr.character_id, '—'),
            gems: asArray<unknown>(mr.gems).map((g) => {
              const gr = rec(g);
              return { slot: idValue(gr.slot, '—'), item_id: idValue(gr.item_id, '—'), state: gr.state ?? null };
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
    uid: idOrNull(r.uid),
    online: Boolean(r.online),
    level: toNum(r.level),
    world_level: toNum(r.world_level),
    team_exp: toNum(r.team_exp),
    map_id: idOrNull(r.map_id),
    stamina: toNum(r.stamina),
    characters: r.characters === undefined || r.characters === null ? null : asArray<unknown>(r.characters).map((c) => {
      const cr = rec(c);
      return {
        inst_id: idValue(cr.inst_id, '—'),
        character_id: idValue(cr.character_id, '—'),
        level: toNum(cr.level),
        break_level: toNum(cr.break_level),
        motive_uniq_id: idOrNull(cr.motive_uniq_id),
      };
    }),
    roster: r.roster === undefined || r.roster === null ? null : asArray<unknown>(r.roster).map((v) => idValue(v)),
    wallet:
      r.wallet === undefined || r.wallet === null
        ? null
        : asArray<unknown>(r.wallet).map((w) => {
            const wr = rec(w);
            return { money_type: idValue(wr.money_type, '—'), amount: toNum(wr.amount) ?? 0 };
          }),
    inventory:
      r.inventory === undefined || r.inventory === null
        ? null
        : asArray<unknown>(r.inventory).map((i) => {
            const ir = rec(i);
            return {
              item_id: idValue(ir.item_id, '—'),
              count: toNum(ir.count) ?? 0,
              name: nullableStr(ir.name),
              category: nullableStr(ir.category),
            };
          }),
    quests: questsRaw
      ? {
          main: main
            ? {
                task_id: idValue(main.task_id, '—'),
                step_idx: toNum(main.step_idx),
                step_id: idOrNull(main.step_id),
                progress_count: toNum(main.progress_count),
              }
            : null,
          accepted_tasks: questsRaw.accepted_tasks ?? null,
          side_tasks_active: asArray<unknown>(questsRaw.side_tasks_active).map((t) => {
            const tr = rec(t);
            return { task_id: idValue(tr.task_id, '—'), step_id: idOrNull(tr.step_id), step_idx: toNum(tr.step_idx) };
          }),
          completed_count: toNum(questsRaw.completed_count),
          tracked_tasks: questsRaw.tracked_tasks ?? null,
        }
      : null,
    team: r.team ?? null,
    reactor: reactorRaw
      ? {
          gems: asArray<unknown>(reactorRaw.gems).map((g) => {
            const gr = rec(g);
            return { inst_id: idValue(gr.inst_id, '—'), slot: idValue(gr.slot, '—'), item_id: idValue(gr.item_id, '—'), state: gr.state ?? null };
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
  // task_id == 0 means "no active task" in the player save (api_quests.rs).
  const hasActiveTask = Boolean(mt && mainTaskId !== null && text(mainTaskId) !== '0' && text(mainTaskId) !== '');
  const action = r.action && typeof r.action === 'object' ? rec(r.action) : null;
  return {
    account: str(r.account),
    main_task: hasActiveTask && mt
      ? {
          task_id: mainTaskId as Id,
          name: nullableStr(mt.name),
          step_id: idOrNull(mt.step_id),
          step_idx: toNum(mt.step_idx),
          step_index: toNum(mt.step_index),
          total_steps: toNum(mt.total_steps),
        }
      : null,
    action: action
      ? {
          action_id: idOrNull(action.action_id),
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
    temp_team: r.temp_team ?? null,
    blockers: asArray<unknown>(r.blockers).map((b) => text(b)).filter(Boolean),
    actions: asArray<unknown>(r.actions).map((a) => {
      const ar = rec(a);
      return { action_id: idValue(ar.action_id, '—'), target_type: idOrNull(ar.target_type), necessary: Boolean(ar.necessary), status: str(ar.status, 'unknown') };
    }),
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

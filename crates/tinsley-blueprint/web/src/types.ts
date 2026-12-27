// BLUEPRINT API types — mirrors docs/blueprint/API-CONTRACT.md (Phase II, v1).
// Shapes the contract leaves open (params, dependencies, compat, manifest, fields…)
// are typed as `unknown` and rendered through <DataValue /> so the UI never invents
// structure the backend did not send.

export type Id = string | number;
export type Role = 'owner' | 'admin' | 'gm' | 'readonly';

export interface User {
  username: string;
  role: Role;
  developer_mode: boolean;
}

/**
 * Deployment environment reported by the backend from TINSLEY_BLUEPRINT_ENVIRONMENT.
 * Never inferred on the client — when absent the UI falls back to an explicit
 * "Environment unknown" state with is_live: false.
 */
export interface EnvironmentInfo {
  id: string;
  label: string;
  description: string;
  is_live: boolean;
}

export const FALLBACK_ENVIRONMENT: EnvironmentInfo = {
  id: 'isolated',
  label: 'Environment unknown',
  description: 'The backend did not report an environment. Treat every action as potentially live until confirmed.',
  is_live: false,
};

export interface AuthStatus {
  initialized: boolean;
  product: string;
  tagline: string;
  environment?: EnvironmentInfo;
}

export interface LoginResponse {
  user: User;
  csrf_token: string;
}

export interface MeResponse {
  user: User;
  csrf_token: string;
}

export type FeatureStatus = 'implemented' | 'partial' | 'unavailable' | 'evidence_blocked';

export interface Feature {
  id: string;
  label: string;
  status: FeatureStatus;
  note: string;
}

export interface CapabilitiesResponse {
  features: Feature[];
}

export interface BuildInfo {
  commit: string;
  branch: string;
  client_version: string;
  dataset_version: string;
  binary_sha256: string;
  verified_tag: string;
}

export interface ServiceStatus {
  id: string;
  label: string;
  port: number | null;
  healthy: boolean;
  pid: number | null;
  detail: unknown;
}

export interface AuditEntry {
  id: Id;
  ts_ms: number;
  actor: string;
  role: string;
  action: string;
  target: unknown;
  result: string;
  detail: unknown;
  correlation_id: unknown;
}

export interface Overview {
  server_time_ms: number;
  environment: EnvironmentInfo;
  build: BuildInfo;
  services: ServiceStatus[];
  online_players: number | null;
  online_source: string;
  registered_accounts: number;
  uptime: { blueprint_seconds: number; gateway_seconds: number | null };
  cpu_percent: number | null;
  memory_mb: number | null;
  dataset: { files: number; task_count: number; source: string };
  last_backup: { name: string; created_at_ms: number } | null;
  recorder: { healthy: boolean; capture_files: number; latest_capture: unknown };
  maintenance: { enabled: boolean; message: string };
  recent_audit: AuditEntry[];
  recent_activity: { ts_ms: number; kind: string; message: string }[];
  availability: { online_players: boolean; cpu_memory: boolean; last_backup: boolean };
}

/* Players */

export interface PlayerSummary {
  account: string;
  uid: Id | null;
  online: boolean;
  level: number | null;
  world_level: number | null;
  team_exp: number | null;
  map_id: Id | null;
  current_task: { task_id: Id; step_id: Id } | null;
  completed_tasks: number | null;
  roster_count: number | null;
  modified_ms: number | null;
  synthetic: boolean;
  account_class?: 'player' | 'tester' | 'synthetic' | string | null;
  account_class_basis?: string | null;
}

export interface PlayerListResponse {
  total: number;
  players: PlayerSummary[];
}

export interface PlayerCharacter {
  inst_id: Id;
  character_id: Id;
  level: number | null;
  break_level: number | null;
  motive_uniq_id: Id | null;
}

export interface PlayerWalletEntry {
  money_type: Id;
  amount: number;
}

export interface PlayerInventoryEntry {
  item_id: Id;
  count: number;
  name: string | null;
  category: string | null;
}

export interface PlayerSideTask {
  task_id: Id;
  step_id: Id | null;
  step_idx: number | null;
}

export interface PlayerQuests {
  main: { task_id: Id; step_idx: number | null; step_id: Id | null; progress_count: number | null } | null;
  accepted_tasks: unknown;
  side_tasks_active: PlayerSideTask[];
  completed_count: number | null;
  tracked_tasks: unknown;
}

export interface PlayerGem {
  slot: Id;
  item_id: Id;
  state: unknown;
}

export interface PlayerTeamMember {
  inst_id: Id;
  character_id: Id;
  gems: PlayerGem[];
}

export interface PlayerTeamSlot {
  slot: Id;
  members: PlayerTeamMember[];
}

export interface ReactorGem {
  inst_id: Id;
  slot: Id;
  item_id: Id;
  state: unknown;
}

export interface PlayerAdminMail {
  mail_id: Id;
  subject: string;
  claimed: boolean;
  delivered_at_ms: number | null;
}

export interface PlayerMail {
  claimed_ids: Id[];
  deleted_ids: Id[];
  admin_mails: PlayerAdminMail[];
}

export interface PlayerFile {
  name: string;
  size: number;
  modified_ms: number | null;
}

export interface PlayerDetail {
  account: string;
  uid: Id | null;
  online: boolean;
  level: number | null;
  world_level: number | null;
  team_exp: number | null;
  map_id: Id | null;
  stamina: number | null;
  characters: PlayerCharacter[] | null;
  roster: Id[] | null;
  wallet: PlayerWalletEntry[] | null;
  inventory: PlayerInventoryEntry[] | null;
  quests: PlayerQuests | null;
  team: unknown;
  reactor: { gems: ReactorGem[] } | null;
  mail: PlayerMail | null;
  files: PlayerFile[] | null;
}

/* Game catalog */

export interface CatalogCategory {
  id: string;
  label: string;
  count: number;
}

export interface CatalogMeta {
  categories: CatalogCategory[];
  rarities: number[];
  total: number;
  provenance: {
    source: string;
    generated_at_ms: number;
    assets_extracted: boolean;
    notes: string[];
  } | null;
}

export interface CatalogItem {
  id: Id;
  name: string;
  category: string;
  rarity: number | null;
  show_type: number | null;
  use_type: number | null;
  icon_url: string | null;
  description: string | null;
  hold_limit: number | null;
  provenance: unknown;
}

export interface CatalogItemDetail extends CatalogItem {
  fields: unknown;
  related: { id: Id; name: string; category: string }[];
}

export interface CatalogPage {
  total: number;
  items: CatalogItem[];
}

/* Sparrow Post */

export interface MailAttachment {
  item_id: Id;
  count: number;
}

export interface MailPayload {
  recipients: 'all' | string[];
  subject: string;
  body: string;
  attachments: MailAttachment[];
  expires_at_ms: number | null;
}

export interface MailPreview {
  recipient_count: number;
  recipients: string[];
  attachments_resolved: { item_id: Id; name: string | null; category: string | null; count: number }[];
  errors: string[];
}

export interface MailSendResponse {
  batch_id: string;
  sent_to: number;
  mail_ids: Id[];
  sent_at_ms: number;
}

export interface MailClaim {
  account: string;
  mail_id: Id;
  claimed: boolean;
  deleted: boolean;
}

export interface MailDelivery {
  batch_id: string;
  created_at_ms: number;
  created_by: string;
  subject: string;
  body: string;
  recipients: string[];
  recipient_count: number;
  attachments: { item_id: Id; count: number; name: string | null }[];
  expires_at_ms: number | null;
  claims: MailClaim[];
}

/* Reward policy */

export interface RewardSourceRule {
  multiplier?: number | null;
  additions: MailAttachment[];
  removals: Id[];
  replacements: { from_item_id: Id; to_item_id: Id; count: number }[];
}

export interface RewardPolicy {
  version: number;
  updated_at_ms: number;
  global: { item_multiplier: number; currency_multiplier: number; exp_multiplier: number };
  categories: Record<string, number>;
  sources: Record<string, RewardSourceRule>;
  protected_item_ids: Id[];
  limits: { max_multiplier: number };
}

export interface RewardPreview {
  original: MailAttachment[];
  effective_multiplier: number;
  per_item: { item_id: Id; original_count: number; final_count: number; protected: boolean; action: unknown }[];
  additions: MailAttachment[];
  removals: Id[];
  replacements: { from_item_id: Id; to_item_id: Id; count: number }[];
  final: MailAttachment[];
  policy_version: number;
  warnings: string[];
  evaluated_policy?: 'draft' | 'saved' | string;
  saved_policy_version?: number | null;
}

/* Economy profiles */

export interface UnsupportedField {
  field: string;
  reason: string;
}

export interface EconomyProfile {
  id: string;
  name: string;
  version: number;
  description: string;
  is_default: boolean;
  created_at_ms: number | null;
  activated_at_ms: number | null;
  fields: Record<string, unknown>;
  applied_fields: string[];
  unsupported_fields: UnsupportedField[];
}

export interface EconomyProfilesResponse {
  active_profile_id: string | null;
  profiles: EconomyProfile[];
}

/* Quest inspector */

export type ConditionStatus = 'verified' | 'failed' | 'unsupported' | 'unknown' | 'missing_evidence';

export interface QuestCondition {
  kind: string;
  status: ConditionStatus | string;
  detail: unknown;
}

export interface QuestInspect {
  account: string;
  main_task: {
    task_id: Id;
    name: string | null;
    step_id: Id | null;
    step_idx: number | null;
    step_index: number | null;
    total_steps: number | null;
  } | null;
  action: { action_id: Id | null; target_type: Id | null; server_target_type: Id | null; params: unknown } | null;
  conditions: QuestCondition[];
  dependencies: unknown;
  map_id: Id | null;
  temp_team: unknown;
  blockers: string[];
  actions: { action_id: Id; target_type: Id | null; necessary: boolean; status: string }[];
  exported_at_ms: number;
}

/* Clockwork */

export interface MonitorStatus {
  services: ServiceStatus[];
  system: { cpu_percent: number | null; memory_mb: number | null; process_uptime_s: number | null };
  logs: Record<string, number | null>;
  updated_at_ms: number;
}

/** GET /api/monitor/history?minutes=60 — real samples only; missing values are null. */
export interface MonitorHistorySample {
  ts_ms: number;
  cpu_percent: number | null;
  memory_mb: number | null;
  online_players: number | null;
  gateway_latency_ms: number | null;
}

export interface MonitorHistory {
  samples: MonitorHistorySample[];
  interval_seconds: number;
  retention_minutes: number;
  generated_at_ms: number;
  notes: string[];
}

export interface LogEntry {
  ts: number | string | null;
  service: string;
  severity: string;
  line: string;
}

export interface LogsResponse {
  entries: LogEntry[];
  total: number;
  truncated: boolean;
}

/* Archive */

export interface CheckpointSummary {
  name: string;
  kind: string | null;
  protected: boolean;
  files: number;
  size_bytes: number;
  created_ms: number | null;
  task_id: Id | null;
  step_idx: number | null;
}

export interface CheckpointFile {
  name: string;
  size_bytes: number;
  sha256: string;
}

export interface CheckpointDetail {
  name: string;
  protected: boolean;
  manifest: unknown;
  files: CheckpointFile[];
}

export interface VerifyResult {
  ok: boolean;
  mismatches: unknown[];
}

export interface CloneResult {
  ok: boolean;
  checkpoint: string;
  source_account: string;
  target_account: string;
  files_cloned: number;
  files: string[];
  pre_checkpoint: string | null;
}

export interface RestoreResult {
  ok: boolean;
  checkpoint: string;
  account: string;
  restored_files: number;
  pre_restore_checkpoint: string | null;
}

/* Foundry */

export interface FoundryBlocker {
  severity: string;
  system: string;
  affected: string;
  note: string;
}

export interface FoundryDataset {
  name: string;
  size_bytes: number;
  sha256: string | null;
}

export interface FoundryRecording {
  name: string;
  kind: string;
  size_bytes: number;
  modified_ms: number | null;
}

export interface FoundrySummary {
  commit: string;
  branch: string;
  datasets: FoundryDataset[];
  compat: unknown;
  recordings: FoundryRecording[];
  blockers: FoundryBlocker[];
  docs: string[];
}

/* Services & builds */

export interface BuildsInfo {
  current_binary_sha256: string;
  verified_baseline_binary_sha256: string;
  verified_tag: string;
  available_binaries: { path: string; sha256: string; modified_ms: number | null }[];
  deployment_supported: boolean;
  note: string;
}

/* Admins */

export interface AdminSummary {
  username: string;
  role: Role;
  created_at_ms: number | null;
  last_login_ms: number | null;
}

export interface AdminsResponse {
  admins: AdminSummary[];
}

export interface MailOptionsResponse {
  accounts: string[];
}

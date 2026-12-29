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
  phase?: string;
  stage?: string;
  version?: string;
  release?: {
    phase?: string;
    stage?: string;
    version?: string;
    mode?: string;
    commit_short?: string;
    commit_source?: string;
    branch?: string;
    working_tree_dirty?: boolean | null;
    build_time_ms?: number | null;
    verified_tag?: string;
  } | null;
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

export interface FeatureTechnical {
  mode?: string;
  endpoints?: string[];
  storage?: string[];
  migrations?: string[];
  implementation?: string;
}

export interface FeatureDiagnostics {
  blockers?: string[];
  failure_mode?: string;
}

export interface Feature {
  id: string;
  label: string;
  status: FeatureStatus;
  /** Short operator-facing explanation (no implementation internals). */
  note: string;
  /** Implementation details (endpoints, storage, migrations, notes). */
  technical?: FeatureTechnical;
  /** Failure blockers and failure-mode notes. */
  diagnostics?: FeatureDiagnostics;
}

export interface CapabilitiesMeta {
  mode?: string;
  database_mode?: boolean;
  account_api_configured?: boolean;
  phase?: string;
  stage?: string;
  capability_schema?: number;
}

export interface CapabilitiesResponse extends CapabilitiesMeta {
  features: Feature[];
}

export interface BuildInfo {
  commit: string;
  commit_short?: string;
  commit_source?: string;
  branch: string;
  repo_head?: string;
  working_tree_dirty?: boolean | null;
  build_time_ms?: number;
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
  ownership?: string | null;
  owned?: boolean | null;
  lifecycle_state?: string | null;
  desired_state?: string | null;
  last_transition_ms?: number | null;
  lifecycle_reason?: string | null;
}

export interface ProcessSnapshot {
  pid: number;
  name: string;
  cpu_percent: number | null;
  memory_mb: number | null;
  uptime_s: number | null;
  creation_time_ms?: number | null;
}

export interface HostTelemetry {
  cpu_percent: number | null;
  memory_used_mb: number | null;
  memory_total_mb: number | null;
  memory_percent: number | null;
}

export interface OverviewTelemetry {
  sampled_at_ms: number | null;
  game_server_process: ProcessSnapshot | null;
  blueprint_process: ProcessSnapshot | null;
  host: HostTelemetry;
  definitions?: Record<string, string>;
  unavailable?: Record<string, boolean>;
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
  source?: string | null;
  actor_kind?: string | null;
}

export interface Overview {
  server_time_ms: number;
  environment: EnvironmentInfo;
  build: BuildInfo;
  services: ServiceStatus[];
  online_players: number | null;
  online_source: string;
  registered_accounts: number;
  account_class_counts?: { player: number; tester: number; synthetic: number; unknown: number } | null;
  account_class_confidence?: string | null;
  account_class_authoritative?: boolean | null;
  database_mode?: boolean;
  database?: {
    mode: string;
    accounts_view?: string;
    online_view?: string;
    note?: string;
  } | null;
  uptime: { blueprint_seconds: number; gateway_seconds: number | null };
  cpu_percent: number | null;
  memory_mb: number | null;
  metrics_sampled_at_ms?: number | null;
  telemetry?: OverviewTelemetry | null;
  dataset: { files: number; task_count: number; source: string };
  last_backup: { name: string; created_at_ms: number } | null;
  recorder: { healthy: boolean; capture_files: number; latest_capture: unknown };
  maintenance: { enabled: boolean; message: string };
  recent_audit: AuditEntry[];
  recent_activity: { ts_ms: number; kind: string; message: string }[];
  availability: { online_players: boolean; cpu_memory: boolean; last_backup: boolean; blueprint_metrics?: boolean; host_metrics?: boolean; game_server_metrics?: boolean };
}

/* Players */

export type AccountClassId = 'player' | 'tester' | 'synthetic' | 'unknown';

export interface ResolvedLocation {
  map_id: Id | number;
  name: string | null;
  display_name: string | null;
  kind: string | null;
  kind_label: string | null;
  region_name: string | null;
  subregion_name: string | null;
  resolved: boolean;
  source?: string | null;
}

export interface ResolvedQuest {
  task_id: Id;
  name: string | null;
  display_name: string;
  resolved: boolean;
  category?: string | null;
  category_id?: number | null;
  kind?: string | null;
  description?: string | null;
  subtitle?: string | null;
  area?: string | null;
  set_name?: string | null;
  set_title?: string | null;
  hidden?: boolean;
  source?: string | null;
  status?: 'active' | 'completed' | string | null;
  step_idx?: number | null;
  step_id?: Id | null;
  objective?: string | null;
  objectives?: string[] | null;
  unresolved_actions?: number | null;
  objective_resolved?: boolean | null;
  origin?: string | null;
  tracked?: boolean | null;
  accepted?: boolean | null;
  progress_count?: number | null;
}

export interface PlayerSummary {
  account: string;
  uid: Id | null;
  online: boolean;
  level: number | null;
  level_label?: string | null;
  world_level: number | null;
  team_exp: number | null;
  map_id: Id | null;
  map_name?: string | null;
  map_label?: string | null;
  map_kind?: string | null;
  map_kind_label?: string | null;
  current_task: {
    task_id: Id;
    step_id: Id | null;
    name?: string | null;
    display_name?: string | null;
    category?: string | null;
    kind?: string | null;
    status?: string | null;
    resolved?: boolean | null;
    objective?: string | null;
    objectives?: string[] | null;
    step_idx?: number | null;
    progress_count?: number | null;
  } | null;
  current_task_name?: string | null;
  current_task_status?: string | null;
  current_task_objective?: string | null;
  active_task_name?: string | null;
  active_task_id?: Id | null;
  active_quest?: ResolvedQuest | null;
  quests_active_count?: number | null;
  completed_tasks: number | null;
  roster_count: number | null;
  modified_ms: number | null;
  synthetic: boolean;
  account_class?: AccountClassId | string | null;
  account_class_basis?: string | null;
  account_class_confidence?: string | null;
  account_class_authoritative?: boolean | null;
}

export interface PlayerListResponse {
  total: number;
  players: PlayerSummary[];
  class_counts?: { player: number; tester: number; synthetic: number; unknown: number; [k: string]: unknown } | null;
  account_class_confidence?: string | null;
  account_class_authoritative?: boolean | null;
}

export interface ResolvedEquipment {
  status: 'equipped' | 'not_equipped' | 'unresolved' | string;
  uniq_id: string | null;
  kind: string | null;
  item_id: string | null;
  name: string | null;
  icon_url: string | null;
  level: number | null;
  rarity: number | null;
  verified: boolean;
  resolved: boolean;
  source?: string | null;
  metadata?: Record<string, unknown> | null;
}

export interface PlayerCharacter {
  inst_id: string;
  character_id: string;
  name?: string | null;
  icon_url?: string | null;
  level: number | null;
  break_level: number | null;
  motive_uniq_id: string | null;
  motive?: ResolvedEquipment | null;
  equipment?: ResolvedEquipment[];
  skin_id?: string | null;
}

export interface PlayerWalletEntry {
  money_type: Id;
  amount: number;
  name?: string | null;
  display_name?: string | null;
  resolved?: boolean | null;
  item_id?: Id | null;
  icon_url?: string | null;
  icon_atlas_path?: string | null;
  premium?: boolean | null;
  source?: string | null;
}

export interface PlayerCurrencyMeta {
  money_type: Id;
  name: string | null;
  display_name: string;
  resolved: boolean;
  item_id: Id | null;
  icon_url: string | null;
  premium: boolean;
  source?: string | null;
}

export interface PlayerInventoryEntry {
  item_id: string;
  count: number;
  name: string | null;
  category: string | null;
  icon_url?: string | null;
  rarity?: number | null;
}

export interface PlayerSideTask {
  task_id: Id;
  step_id: Id | null;
  step_idx: number | null;
  name?: string | null;
  display_name?: string | null;
  resolved?: boolean | null;
  category?: string | null;
  kind?: string | null;
  objective?: string | null;
  objectives?: string[] | null;
  area?: string | null;
  hidden?: boolean;
  tracked?: boolean | null;
  accepted?: boolean | null;
  status?: string | null;
}

export interface PlayerQuests {
  main: ResolvedQuest | null;
  accepted_tasks: unknown;
  accepted_quests?: ResolvedQuest[];
  side_tasks_active: PlayerSideTask[];
  active_quests?: ResolvedQuest[];
  primary_active?: ResolvedQuest | null;
  tracked_quests?: ResolvedQuest[];
  completed_count: number | null;
  tracked_tasks: unknown;
}

export interface PlayerGem {
  slot: Id;
  item_id: string;
  state: unknown;
}

export interface PlayerTeamMember {
  inst_id: string;
  character_id: string;
  name?: string | null;
  gems: PlayerGem[];
}

export interface PlayerTeamSlot {
  slot: Id;
  members: PlayerTeamMember[];
}

export interface ReactorGem {
  inst_id: string;
  slot: Id;
  item_id: string;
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
  account_class?: AccountClassId | string | null;
  account_class_basis?: string | null;
  account_class_confidence?: string | null;
  account_class_authoritative?: boolean | null;
  uid: Id | null;
  online: boolean;
  level: number | null;
  level_label?: string | null;
  world_level: number | null;
  world_level_label?: string | null;
  team_exp: number | null;
  team_exp_label?: string | null;
  map_id: Id | null;
  map_name?: string | null;
  map_label?: string | null;
  map_kind?: string | null;
  map_kind_label?: string | null;
  location?: ResolvedLocation | null;
  active_task_name?: string | null;
  current_task_name?: string | null;
  current_task_status?: string | null;
  stamina: number | null;
  stamina_label?: string | null;
  characters: PlayerCharacter[] | null;
  roster: Id[] | null;
  wallet: PlayerWalletEntry[] | null;
  currency_catalog?: PlayerCurrencyMeta[] | null;
  inventory: PlayerInventoryEntry[] | null;
  quests: PlayerQuests | null;
  terminology?: Record<string, { label: string; source?: string | null; verified?: boolean }> | null;
  metadata?: { loaded?: boolean; schema?: number | null; coverage?: unknown } | null;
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
  entity_id?: string;
  rarity?: number | null;
  equipment_level?: number | null;
  variant_label?: string;
  display_name?: string;
  icon_url?: string | null;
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
    display_name?: string | null;
    resolved?: boolean | null;
    category?: string | null;
    category_id?: number | null;
    kind?: string | null;
    description?: string | null;
    subtitle?: string | null;
    area?: string | null;
    set_name?: string | null;
    set_title?: string | null;
    hidden?: boolean;
    source?: string | null;
    status?: 'active' | 'completed' | string | null;
    is_active?: boolean | null;
    step_id: Id | null;
    step_idx: number | null;
    step_index: number | null;
    total_steps: number | null;
    objective?: string | null;
    objectives?: string[] | null;
    unresolved_actions?: number | null;
    objective_resolved?: boolean | null;
  } | null;
  quest?: ResolvedQuest | null;
  primary_selection?: {
    category: string;
    reason: string;
    task_id: Id | null;
    step_idx: number | null;
    priority_order: string[];
  } | null;
  persisted_pointer?: {
    task_id: Id | null;
    step_idx: number | null;
    completed: boolean;
  } | null;
  quests?: {
    main: ResolvedQuest | null;
    tracked: ResolvedQuest[];
    accepted: ResolvedQuest[];
    active: ResolvedQuest[];
    active_side_tasks: ResolvedQuest[];
    completed_count: number | null;
    primary_active: ResolvedQuest | null;
  } | null;
  action: { action_id: Id | null; description?: string | null; resolved?: boolean | null; target_type: Id | null; server_target_type: Id | null; params: unknown } | null;
  conditions: QuestCondition[];
  dependencies: unknown;
  map_id: Id | null;
  map_name?: string | null;
  location?: ResolvedLocation | null;
  temp_team: unknown;
  blockers: string[];
  actions: { action_id: Id; description?: string | null; resolved?: boolean | null; target_type: Id | null; necessary: boolean; status: string }[];
  metadata?: { loaded?: boolean; schema?: number | null; coverage?: unknown } | null;
  exported_at_ms: number;
}

/* Clockwork */

export interface MonitorStatus {
  services: ServiceStatus[];
  system: {
    cpu_percent: number | null;
    memory_mb: number | null;
    process_uptime_s: number | null;
    sampled_at_ms?: number | null;
    game_process?: ProcessSnapshot | null;
    blueprint_process?: ProcessSnapshot | null;
    host_cpu_percent?: number | null;
    host_memory_used_mb?: number | null;
    host_memory_total_mb?: number | null;
    host_memory_percent?: number | null;
  };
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
  gateway_listening: boolean | null;
  game_pid: number | null;
  blueprint_cpu_percent: number | null;
  blueprint_memory_mb: number | null;
  host_cpu_percent: number | null;
  host_memory_used_mb: number | null;
  host_memory_total_mb: number | null;
}

export interface MonitorHistory {
  samples: MonitorHistorySample[];
  interval_seconds: number;
  retention_minutes: number;
  generated_at_ms: number;
  notes: string[];
  last_valid?: Record<string, number | null> | null;
  definitions?: Record<string, string> | null;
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

/* Database mode (G4) */

export interface DatabaseHealthCheck {
  id: string;
  label: string;
  ok: boolean;
  note: string;
}

export interface DatabaseHealthRelation {
  id?: string;
  relation: string;
  purpose: string;
  select?: boolean;
  granted?: boolean;
  feature?: string;
}

export interface DatabaseHealth {
  mode: string;
  database_mode: boolean;
  status: string;
  ok: boolean;
  connected: boolean;
  schema_version: number;
  expected_schema_version: number;
  schema_ok: boolean;
  server_version: string;
  role: string;
  database: string;
  accounts_visible: number | null;
  latency_ms: number;
  pool: { size: number; idle: number; max_connections: number };
  account_api_configured: boolean;
  game_write_privilege: boolean;
  readable: DatabaseHealthRelation[];
  recommended_grants: DatabaseHealthRelation[];
  missing_grants?: string[];
  checks: DatabaseHealthCheck[];
  generated_at_ms: number;
  note: string;
}

export interface DbSnapshotMetadata {
  snapshot_id: string;
  account_id: string;
  account?: string | null;
  name: string;
  source: string;
  source_revision?: number | null;
  created_at_ms?: number | null;
  sha256: string;
  payload_ref?: string | null;
  metadata_only?: boolean;
}

export interface DbInviteCode {
  invite_id: string;
  max_uses: number;
  uses: number;
  expires_at_ms?: number | null;
  created_by: string;
  created_at_ms?: number | null;
  disabled_at_ms?: number | null;
  note?: string | null;
}

export interface DbRegistrationPolicy {
  singleton?: boolean;
  policy: string;
  updated_by?: string | null;
  updated_at_ms?: number | null;
}

export interface DbInvitesResponse {
  count: number;
  invites: DbInviteCode[];
  database_mode: boolean;
  source: string;
  note?: string;
}

export interface DbRegistrationPolicyResponse {
  policy: DbRegistrationPolicy | null;
  database_mode: boolean;
  source: string;
  note?: string;
}

export interface DbCharacterRow {
  inst_id: string;
  character_id: string;
  name?: string | null;
  icon_url?: string | null;
  level: number;
  exp?: number;
  break_level: number;
  motive_uniq_id: string;
  motive?: ResolvedEquipment | null;
  equipment?: ResolvedEquipment[];
  skin_id?: string;
  updated_at_ms?: number | null;
}

export interface DbInventoryRow {
  item_id: string;
  count: number;
  name: string;
  category?: string;
  icon_url?: string | null;
  rarity?: number | null;
  position?: number;
}

export interface DbWalletRow {
  money_type: number;
  amount: number;
  display_name?: string;
  name?: string | null;
}

export interface DbDossierGameplay {
  available: boolean;
  status: string;
  read_only?: boolean;
  source?: string[];
  unavailable_surfaces?: string[];
  note?: string;
  reason?: string;
  required_work?: string;
  progress?: unknown;
  team_state?: unknown;
  team_members?: unknown[];
  characters?: unknown[];
  roster?: unknown[];
  inventory?: unknown[];
  wallets?: unknown[];
  wallet_legacy?: unknown;
  unique_items?: unknown[];
  quest_states?: unknown[];
  quest_completions?: unknown[];
  accepted_tasks?: unknown[];
}

export interface DbAccountSummary {
  account_id: string;
  account: string;
  username_display: string;
  status: string;
  role_id: string | null;
  state_rev: number | null;
  existing_account: boolean;
  created_at_ms: number | null;
  updated_at_ms: number | null;
  online: boolean;
  online_sessions: number;
  account_class?: string | null;
  account_class_basis?: string | null;
  protected?: boolean;
  mutation_gate?: string | null;
  source?: string | null;
}

export interface DbAccountListResponse {
  total: number;
  limit: number;
  offset: number;
  accounts: DbAccountSummary[];
  database_mode: boolean;
  source: string;
  account_api_configured: boolean;
  protected_accounts?: string[];
}

export interface DbOnlineSession {
  session_id: string;
  instance_id: string;
  process_kind: string;
  pid: number | null;
  conn_id: number | null;
  revision_seen: number;
  created_at_ms: number;
  last_seen_at_ms: number;
  lease_expires_at_ms: number;
  state: string;
}

export interface DbAuditRow {
  id: number | string;
  ts_ms: number;
  actor: string;
  actor_kind?: string;
  role: string;
  action: string;
  target: string | null;
  result: string;
  detail: unknown;
  correlation_id: string | null;
}

export interface DbAccountDetail {
  account_id: string;
  account: string;
  username_display?: string;
  status: string;
  role_id: string | null;
  state_rev: number | null;
  existing_account: boolean;
  created_at_ms: number | null;
  updated_at_ms: number | null;
  online: boolean;
  online_sessions_detail: DbOnlineSession[];
  recent_admin_audit: DbAuditRow[];
  account_class?: string | null;
  account_class_basis?: string | null;
  protected?: boolean;
  mutation_gate?: string | null;
  database_mode: boolean;
  persistence: Record<string, unknown>;
}

export interface DbMailClaim {
  account: string;
  account_id?: string;
  mail_id: number;
  delivered: boolean;
  read: boolean;
  claimed: boolean;
  deleted: boolean;
  delivered_at_ms: number | null;
  read_at_ms?: number | null;
  claimed_at_ms: number | null;
  deleted_at_ms?: number | null;
  entitlement_key?: string | null;
  welcome_mode?: string | null;
  welcome_expires_at_ms?: number | null;
}

export interface DbAdminMail {
  mail_id: number;
  batch_id?: string | null;
  sender?: string;
  subject: string;
  created_at_ms: number;
  expires_at_ms: number | null;
  created_by?: string;
  delivered_at_ms: number | null;
  claimed: boolean;
  delivered?: boolean;
  deleted?: boolean;
}

export interface DbWelcomeDelivery {
  mail_id: number;
  mode: string;
  entitlement_key: string;
  expires_at_ms: number | null;
  delivered_at_ms: number | null;
  read_at_ms: number | null;
  claimed_at_ms: number | null;
  deleted_at_ms: number | null;
}

export interface DbDossier {
  account: string;
  account_id: string;
  status: string;
  online: boolean;
  level?: number;
  team_exp?: number;
  map_id?: number;
  map_name?: string | null;
  map_label?: string | null;
  current_task_name?: string | null;
  characters?: DbCharacterRow[];
  roster?: string[];
  wallet?: DbWalletRow[];
  inventory?: DbInventoryRow[];
  unique_items?: unknown[];
  wallet_legacy?: { amount: number; updated_at_ms?: number | null } | null;
  quests?: {
    main?: unknown;
    accepted_tasks?: unknown[];
    accepted_quests?: unknown[];
    side_tasks_active?: unknown[];
    active_quests?: unknown[];
    primary_active?: unknown;
    tracked_quests?: unknown[];
    completed_count?: number;
    tracked_tasks?: unknown[];
  };
  team?: {
    slot?: number;
    team_level?: number;
    team_exp?: number;
    pending_team_exp?: number;
    members?: unknown[];
    members_detail?: unknown[];
  } | null;
  mail: {
    claimed_ids: number[];
    deleted_ids: number[];
    admin_mails: DbAdminMail[];
    claims: DbMailClaim[];
    welcome_deliveries: DbWelcomeDelivery[];
  };
  gameplay: DbDossierGameplay;
  account_snapshots: {
    available: boolean;
    status?: string;
    read_only?: boolean;
    metadata_only?: boolean;
    items?: DbSnapshotMetadata[];
    reason?: string;
    mutations?: string;
  };
  persistence: Record<string, unknown>;
  note: string;
}

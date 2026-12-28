import { createContext, useContext } from 'react';
import type { CapabilitiesMeta, EnvironmentInfo, Feature, User } from './types';
import type { Tone } from './format';

export interface SessionValue {
  user: User;
  /** Backend-reported deployment environment (never inferred on the client). */
  environment: EnvironmentInfo;
  features: Feature[];
  capabilitiesLoaded: boolean;
  /** Top-level capability report metadata (mode, phase, account API readiness). */
  capabilityMeta?: CapabilitiesMeta;
  reloadCapabilities: () => void;
  openDevMode: (enable: boolean) => void;
  logout: () => void;
  logoutPending: boolean;
}

export const SessionContext = createContext<SessionValue | null>(null);

export function useSession(): SessionValue {
  const value = useContext(SessionContext);
  if (!value) throw new Error('useSession must be used inside the BLUEPRINT app shell');
  return value;
}

/** Reads the session environment without throwing (useful for overlays and optional context). */
export function useEnvironmentOrNull(): EnvironmentInfo | null {
  const value = useContext(SessionContext);
  return value ? value.environment : null;
}

/** Visual family for an environment: isolated (slate/blue), staging (amber), live (emerald/gold). */
export function environmentKind(env: Pick<EnvironmentInfo, 'id' | 'is_live'>): 'isolated' | 'staging' | 'live' {
  if (env.is_live || env.id.toLowerCase() === 'live') return 'live';
  if (env.id.toLowerCase() === 'staging') return 'staging';
  return 'isolated';
}

/** Short label for narrow viewports and tight chips. */
export function environmentShortLabel(env: EnvironmentInfo): string {
  const kind = environmentKind(env);
  if (kind === 'live') return 'Live';
  if (kind === 'staging') return 'Staging';
  if (env.label.toLowerCase().includes('unknown')) return 'Unknown';
  return 'Isolated';
}

export function isAdminRole(role: string): boolean {
  return role === 'owner' || role === 'admin';
}

export function isStaffRole(role: string): boolean {
  return role === 'owner' || role === 'admin' || role === 'gm';
}

export const ROLE_OPTIONS: { value: 'owner' | 'admin' | 'gm' | 'readonly'; label: string; hint: string }[] = [
  { value: 'owner', label: 'Owner', hint: 'Full control, including administrators and protected operations.' },
  { value: 'admin', label: 'Admin', hint: 'Policies, economy, archive, services, admins and audit.' },
  { value: 'gm', label: 'Game Master', hint: 'Sparrow Post delivery, checkpoint inspection and verification.' },
  { value: 'readonly', label: 'Read-only', hint: 'Read access to players, catalog, quests, rewards, monitoring and Foundry.' },
];

export function roleLabel(role: string): string {
  const found = ROLE_OPTIONS.find((r) => r.value === role);
  if (found) return found.label;
  return role ? role.charAt(0).toUpperCase() + role.slice(1) : 'Unknown';
}

export function roleTone(role: string): Tone {
  switch (role) {
    case 'owner':
      return 'gold';
    case 'admin':
      return 'info';
    case 'gm':
      return 'ok';
    default:
      return 'muted';
  }
}

/** Find capability features by id/label pattern (so UI never offers features the server marks unavailable). */
export function findFeatures(features: Feature[], pattern: RegExp): Feature[] {
  return features.filter((f) => pattern.test(f.id) || pattern.test(f.label));
}

/**
 * Resolve one capability by its exact backend id (see api_misc.rs capabilities_value).
 * Falls back to a label match only when no id matches.
 */
export function findCapability(features: Feature[], id: string): Feature | undefined {
  const wanted = id.trim().toLowerCase();
  return (
    features.find((f) => f.id.toLowerCase() === wanted) ??
    features.find((f) => f.label.trim().toLowerCase() === wanted)
  );
}

export function featureBlocks(feature: Feature | undefined | null): boolean {
  return Boolean(feature && (feature.status === 'unavailable' || feature.status === 'evidence_blocked'));
}

/** Capability lookup bound to the current session (not reactive across a reload, but pages remount). */
export function useCapability(id: string): { feature: Feature | undefined; blocked: boolean; loaded: boolean } {
  const { features, capabilitiesLoaded } = useSession();
  const feature = findCapability(features, id);
  return { feature, blocked: featureBlocks(feature), loaded: capabilitiesLoaded };
}

/**
 * True only when the backend reports the explicit Blueprint database-mode
 * capability (present only under TINSLEY_BLUEPRINT_DB_MODE=1). File mode keeps
 * its existing views and endpoints unchanged.
 */
export function useDatabaseMode(): boolean {
  const { features, capabilitiesLoaded } = useSession();
  if (!capabilitiesLoaded) return false;
  return findCapability(features, 'database_mode')?.status === 'implemented';
}

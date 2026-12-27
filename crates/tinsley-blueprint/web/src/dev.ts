// Developer Mode direct-mutation boundary.
//
// Backend routes (verified in crates/tinsley-blueprint/src/api_players.rs):
//   POST /api/players/{account}/dev/items   { op: "add"|"remove", item_id, count, confirm: "EDIT PLAYER" }
//   POST /api/players/{account}/dev/wallet  { money_type, delta (signed, non-zero), confirm: "EDIT PLAYER" }
//
// Every action is gated by the backend: owner/admin + Developer Mode, a typed
// confirmation token, an offline target (both gateways stopped), and an automatic
// pre-edit checkpoint. Failures are surfaced verbatim.

import type { Id, ServiceStatus } from './types';
import { text } from './format';

export const DEV_CONFIRM = {
  /** Backend confirm token for both dev/items and dev/wallet. */
  editPlayer: 'EDIT PLAYER',
  addItem: 'EDIT PLAYER',
  removeItem: 'EDIT PLAYER',
  wallet: 'EDIT PLAYER',
} as const;

export const DEV_CONFIRM_TOKEN = 'EDIT PLAYER';

export type DevItemOp = 'add' | 'remove';

function accountPath(account: string): string {
  return `/api/players/${encodeURIComponent(account)}`;
}

/** Single endpoint for both add and remove; the op travels in the body. */
export function devItemsPath(account: string): string {
  return `${accountPath(account)}/dev/items`;
}
/** @deprecated use devItemsPath with op:"add" */
export function devAddItemPath(account: string): string {
  return devItemsPath(account);
}
/** @deprecated use devItemsPath with op:"remove" */
export function devRemoveItemPath(account: string): string {
  return devItemsPath(account);
}

export function devWalletPath(account: string): string {
  return `${accountPath(account)}/dev/wallet`;
}

export interface DevItemPayload {
  op: DevItemOp;
  item_id: Id;
  count: number;
  confirm: string;
}

export type WalletAdjustMode = 'add' | 'subtract' | 'set';

export interface DevWalletPayload {
  money_type: Id;
  /** Signed non-zero delta: add = +amount, subtract = -amount, set = target - current. */
  delta: number;
  confirm: string;
}

/** Numeric-looking IDs are sent as numbers; everything else is preserved as a string. */
export function coerceItemId(id: Id | string): Id {
  if (typeof id === 'number') return id;
  const trimmed = id.trim();
  if (/^\d+$/.test(trimmed) && Number.isSafeInteger(Number(trimmed))) return Number(trimmed);
  return trimmed;
}

/**
 * Signed delta for the dev wallet endpoint.
 * add → +amount, subtract → -amount, set → target - currentBalance.
 */
export function walletDelta(mode: WalletAdjustMode, amount: number, currentBalance: number): number {
  if (mode === 'add') return amount;
  if (mode === 'subtract') return -amount;
  return amount - currentBalance;
}

/** Backend limits: |delta| <= 1_000_000_000 and delta != 0; item count 1..=999999. */
export const DEV_WALLET_DELTA_MAX = 1_000_000_000;
export const DEV_ITEM_COUNT_MAX = 999_999;

/* ------------------------------------------------------------------ */
/* Gateway posture (derived from GET /api/services)                    */
/* Offline-only mutations require BOTH the game gateway AND the        */
/* recorder gateway to be stopped.                                     */
/* ------------------------------------------------------------------ */

export interface GatewayState {
  /** false when the service list could not be read or reports neither gateway */
  known: boolean;
  /** true when EITHER gateway is listening */
  running: boolean;
  /** label of the running gateway (or the game gateway when both are stopped) */
  label: string;
  /** port of the running gateway, or null */
  port: number | null;
  /** pid of the running gateway, or null */
  pid: number | null;
  gameRunning: boolean;
  recorderRunning: boolean;
}

export function deriveGateway(services: ServiceStatus[] | null | undefined): GatewayState {
  const list = services ?? [];
  const game = list.find((s) => s.id === 'game_gateway');
  const recorder = list.find((s) => s.id === 'recorder_gateway');
  if (!game && !recorder) {
    return { known: false, running: false, label: 'Game gateway', port: null, pid: null, gameRunning: false, recorderRunning: false };
  }
  const running = [game, recorder].find((s) => s && s.healthy) ?? null;
  return {
    known: true,
    running: Boolean(running),
    label: running ? running.label || 'Gateway' : game?.label || 'Game gateway',
    port: running ? running.port : null,
    pid: running ? running.pid : null,
    gameRunning: Boolean(game && game.healthy),
    recorderRunning: Boolean(recorder && recorder.healthy),
  };
}

export function gatewayBlockReason(gateway: GatewayState, playerOnline?: boolean): string | null {
  if (playerOnline) return 'The player is currently online. Offline-only actions are disabled.';
  if (gateway.known && gateway.running) {
    const which = gateway.gameRunning && gateway.recorderRunning
      ? 'The game gateway and recorder gateway are both running'
      : gateway.gameRunning
        ? `The game gateway is running${gateway.port ? ` on port ${gateway.port}` : ''}`
        : `The recorder gateway is running${gateway.port ? ` on port ${gateway.port}` : ''}`;
    return `${which}. Both the game gateway and recorder gateway must be stopped in Services & Builds before editing player saves.`;
  }
  return null;
}

export function textId(id: Id | null | undefined): string {
  return id === null || id === undefined ? '' : text(id);
}

import type { IconName } from './Icons';
import type { PageId } from '../router';

export interface NavItem {
  id: PageId;
  label: string;
  icon: IconName;
  group: string;
  description: string;
  keywords: string;
}

export interface NavGroup {
  label: string;
  items: NavItem[];
}

const GROUPS: { label: string; items: Omit<NavItem, 'group'>[] }[] = [
  {
    label: 'Command Center',
    items: [
      { id: 'overview', label: 'Overview', icon: 'overview', description: 'Service health, metrics and recent activity', keywords: 'command center dashboard health status home' },
      { id: 'players', label: 'Players', icon: 'users', description: 'Search saves, progression, inventory and developer actions', keywords: 'accounts saves roster wallet inventory dev mode' },
    ],
  },
  {
    label: 'World',
    items: [
      { id: 'catalog', label: 'Game Catalog', icon: 'book', description: 'Browse items, icons, rarity and provenance', keywords: 'items database icons assets' },
      { id: 'sparrow', label: 'Sparrow Post', icon: 'send', description: 'Compose in-game mail and track claims', keywords: 'mail inbox attachments dispatch gifts' },
      { id: 'quests', label: 'Quest Inspector', icon: 'map', description: 'Read-only quest conditions, blockers and export', keywords: 'tasks steps conditions blockers' },
      { id: 'rewards', label: 'Rewards & Economy', icon: 'sliders', description: 'Reward policy engine and economy profiles', keywords: 'policy multiplier profile economy currency' },
    ],
  },
  {
    label: 'Operations',
    items: [
      { id: 'clockwork', label: 'Clockwork', icon: 'activity', description: 'Service monitoring and live log tail', keywords: 'monitor logs diagnostics health' },
      { id: 'archive', label: 'Archive', icon: 'archive', description: 'Checkpoints, integrity checks, clone and restore', keywords: 'checkpoints snapshot backup verify restore clone' },
      { id: 'foundry', label: 'Foundry', icon: 'layers', description: 'Datasets, compatibility, blockers and diagnostics', keywords: 'datasets evidence recordings docs diagnostic bundle' },
      { id: 'services', label: 'Services & Builds', icon: 'server', description: 'Controlled service lifecycle and build posture', keywords: 'start stop restart build binary gateway recorder' },
      { id: 'audit', label: 'Audit Log', icon: 'scroll', description: 'Privileged action history, newest first', keywords: 'history security actions events' },
    ],
  },
  {
    label: 'Settings',
    items: [
      { id: 'settings', label: 'Settings & Admins', icon: 'settings', description: 'Administrators, your password and capabilities', keywords: 'admins users password account capabilities' },
    ],
  },
];

export const NAV_GROUPS: NavGroup[] = GROUPS.map((g) => ({
  label: g.label,
  items: g.items.map((item) => ({ ...item, group: g.label })),
}));

export const NAV_ITEMS: NavItem[] = NAV_GROUPS.flatMap((g) => g.items);

export function navItem(id: PageId): NavItem {
  return NAV_ITEMS.find((n) => n.id === id) ?? NAV_ITEMS[0];
}

// Hash-based router (no runtime dependency). Deep links survive reloads:
//   #/players/<account>          #/catalog/item/<id>          #/sparrow?items=<id>:<count>
//   #/quests?account=<account>   #/rewards?tab=economy        #/<page>

export const PAGE_IDS = [
  'overview',
  'players',
  'catalog',
  'sparrow',
  'quests',
  'rewards',
  'clockwork',
  'archive',
  'foundry',
  'services',
  'audit',
  'settings',
] as const;

export type PageId = (typeof PAGE_IDS)[number];

export interface Route {
  page: PageId;
  path: string[];
  query: Record<string, string>;
}

export function parseRoute(hash: string): Route {
  const raw = hash.replace(/^#/, '').replace(/^\/+/, '');
  const qIndex = raw.indexOf('?');
  const pathPart = qIndex >= 0 ? raw.slice(0, qIndex) : raw;
  const queryPart = qIndex >= 0 ? raw.slice(qIndex + 1) : '';
  const segments = pathPart
    .split('/')
    .filter(Boolean)
    .map((s) => {
      try {
        return decodeURIComponent(s);
      } catch {
        return s;
      }
    });
  const first = segments[0] ?? '';
  const page: PageId = (PAGE_IDS as readonly string[]).includes(first) ? (first as PageId) : 'overview';
  const path = (PAGE_IDS as readonly string[]).includes(first) ? segments.slice(1) : [];
  const query: Record<string, string> = {};
  if (queryPart) {
    const params = new URLSearchParams(queryPart);
    params.forEach((value, key) => {
      if (!(key in query)) query[key] = value;
    });
  }
  return { page, path, query };
}

export function navigate(to: string, options: { replace?: boolean } = {}): void {
  const clean = to.replace(/^#/, '').replace(/^\/+/, '');
  const next = `#/${clean}`;
  if (options.replace) {
    if (window.location.hash === next) return;
    const url = `${window.location.pathname}${window.location.search}${next}`;
    window.history.replaceState(null, '', url);
    try {
      window.dispatchEvent(new HashChangeEvent('hashchange'));
    } catch {
      window.dispatchEvent(new Event('hashchange'));
    }
    return;
  }
  if (window.location.hash !== next) {
    window.location.hash = next;
  }
}

export function routeHref(to: string): string {
  return `#/${to.replace(/^#/, '').replace(/^\/+/, '')}`;
}

/** Encodes a single path segment (account name, item id) for use inside a route. */
export function encodePath(segment: string): string {
  return encodeURIComponent(segment);
}

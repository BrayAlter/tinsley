import { useCallback, useEffect, useRef, useState } from 'react';
import type { DependencyList } from 'react';
import { ApiError, api, toApiError } from './api';
import { parseRoute } from './router';
import type { Route } from './router';
import type { MailOptionsResponse } from './types';
import { asArray, text } from './format';

/* ------------------------------------------------------------------ */
/* useAsync — load / reload with stale-response protection             */
/* ------------------------------------------------------------------ */

export interface AsyncState<T> {
  data: T | null;
  error: ApiError | null;
  loading: boolean;
  loadedAt: number | null;
}

export function useAsync<T>(
  loader: (signal: AbortSignal) => Promise<T>,
  deps: DependencyList,
): AsyncState<T> & { reload: (silent?: boolean) => void } {
  const [state, setState] = useState<AsyncState<T>>({ data: null, error: null, loading: true, loadedAt: null });
  const seqRef = useRef(0);
  const abortRef = useRef<AbortController | null>(null);
  const loaderRef = useRef(loader);
  loaderRef.current = loader;

  const run = useCallback((silent: boolean) => {
    const seq = ++seqRef.current;
    abortRef.current?.abort();
    const ctrl = new AbortController();
    abortRef.current = ctrl;
    setState((s) => ({ data: silent ? s.data : null, error: null, loading: true, loadedAt: s.loadedAt }));
    loaderRef.current(ctrl.signal).then(
      (data) => {
        if (seq !== seqRef.current) return;
        setState({ data, error: null, loading: false, loadedAt: Date.now() });
      },
      (err: unknown) => {
        if (seq !== seqRef.current || ctrl.signal.aborted) return;
        setState((s) => ({ ...s, loading: false, error: toApiError(err) }));
      },
    );
  }, []);

  useEffect(() => {
    run(false);
    return () => {
      seqRef.current += 1;
      abortRef.current?.abort();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);

  const reload = useCallback((silent = true) => run(silent), [run]);
  return { ...state, reload };
}

/* ------------------------------------------------------------------ */
/* useDebounced                                                        */
/* ------------------------------------------------------------------ */

export function useDebounced<T>(value: T, delayMs = 300): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const t = window.setTimeout(() => setDebounced(value), delayMs);
    return () => window.clearTimeout(t);
  }, [value, delayMs]);
  return debounced;
}

/* ------------------------------------------------------------------ */
/* Route hook                                                          */
/* ------------------------------------------------------------------ */

export function useRoute(): Route {
  const [route, setRoute] = useState<Route>(() => parseRoute(window.location.hash));
  useEffect(() => {
    const onChange = () => setRoute(parseRoute(window.location.hash));
    window.addEventListener('hashchange', onChange);
    return () => window.removeEventListener('hashchange', onChange);
  }, []);
  return route;
}

/* ------------------------------------------------------------------ */
/* Polling helper: calls tick on an interval while active and visible  */
/* ------------------------------------------------------------------ */

export function useInterval(tick: () => void, intervalMs: number, active = true): void {
  const tickRef = useRef(tick);
  tickRef.current = tick;
  useEffect(() => {
    if (!active) return;
    const id = window.setInterval(() => {
      if (!document.hidden) tickRef.current();
    }, intervalMs);
    return () => window.clearInterval(id);
  }, [active, intervalMs]);
}

/* ------------------------------------------------------------------ */
/* Accounts (for pickers) — GET /api/mail/options                      */
/* ------------------------------------------------------------------ */

export interface AccountsState {
  accounts: string[];
  loading: boolean;
  error: ApiError | null;
  reload: () => void;
}

export function normalizeAccounts(raw: unknown): string[] {
  const obj = raw && typeof raw === 'object' ? (raw as { accounts?: unknown }) : {};
  const list = asArray<unknown>(obj.accounts ?? raw)
    .map((a) => text(a))
    .filter((a) => a && a.toLowerCase() !== 'all');
  return Array.from(new Set(list)).sort((a, b) => a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' }));
}

export function useAccounts(): AccountsState {
  const state = useAsync((signal) => api<MailOptionsResponse>('/api/mail/options', { signal }).then((r) => normalizeAccounts(r)), []);
  return { accounts: state.data ?? [], loading: state.loading, error: state.error, reload: () => state.reload(false) };
}

/* ------------------------------------------------------------------ */
/* Copy to clipboard                                                   */
/* ------------------------------------------------------------------ */

export async function copyText(value: string): Promise<boolean> {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(value);
      return true;
    }
  } catch {
    /* fall through to legacy path */
  }
  try {
    const ta = document.createElement('textarea');
    ta.value = value;
    ta.setAttribute('readonly', '');
    ta.className = 'clipboard-proxy';
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand('copy');
    ta.remove();
    return ok;
  } catch {
    return false;
  }
}

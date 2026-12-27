// Fetch wrapper for the Blueprint API.
// - sends the session cookie (credentials: 'include')
// - attaches X-CSRF-Token to every mutating request once a token is known
// - funnels 401 responses to the app shell (bp:unauthorized) so the UI returns to login
// - normalises {error:{code,message}} payloads into ApiError

export type HttpMethod = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';

export class ApiError extends Error {
  status: number;
  code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.code = code;
  }
}

export function toApiError(err: unknown): ApiError {
  if (err instanceof ApiError) return err;
  if (err instanceof Error) {
    if (err.name === 'AbortError') return new ApiError(0, 'aborted', 'Request was cancelled.');
    return new ApiError(0, 'client_error', err.message || 'Unexpected client error.');
  }
  return new ApiError(0, 'client_error', 'Unexpected client error.');
}

let csrfToken: string | null = null;

export function setCsrfToken(token: string | null): void {
  csrfToken = token;
}

export function getCsrfToken(): string | null {
  return csrfToken;
}

export const UNAUTHORIZED_EVENT = 'bp:unauthorized';

function defaultMessage(status: number, statusText: string): string {
  switch (status) {
    case 400:
      return 'The request was rejected as invalid.';
    case 401:
      return 'Your session has ended. Sign in again to continue.';
    case 403:
      return 'You do not have permission to perform this action.';
    case 404:
      return 'The requested resource was not found.';
    case 409:
      return 'The request conflicts with the current state.';
    case 429:
      return 'Too many requests. Wait a moment and try again.';
    case 500:
    case 502:
    case 503:
    case 504:
      return 'The Blueprint service encountered an error.';
    default:
      return statusText || `Request failed with status ${status}.`;
  }
}

function parseErrorMessage(parsed: unknown, status: number, statusText: string): { code: string; message: string } {
  const fallback = defaultMessage(status, statusText);
  if (parsed && typeof parsed === 'object' && 'error' in parsed) {
    const err = (parsed as { error?: unknown }).error;
    if (err && typeof err === 'object') {
      const code = 'code' in err && typeof (err as { code?: unknown }).code === 'string' ? (err as { code: string }).code : `http_${status}`;
      const message = 'message' in err && typeof (err as { message?: unknown }).message === 'string' ? (err as { message: string }).message : '';
      return { code, message: message || fallback };
    }
    if (typeof err === 'string' && err) return { code: `http_${status}`, message: err };
  }
  return { code: `http_${status}`, message: fallback };
}

export interface RequestOptions {
  method?: HttpMethod;
  body?: unknown;
  signal?: AbortSignal;
}

export async function api<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const method = options.method ?? 'GET';
  const mutating = method !== 'GET';
  const headers: Record<string, string> = { Accept: 'application/json' };
  if (options.body !== undefined) headers['Content-Type'] = 'application/json';
  if (mutating && csrfToken) headers['X-CSRF-Token'] = csrfToken;

  let res: Response;
  try {
    res = await fetch(path, {
      method,
      headers,
      credentials: 'include',
      cache: 'no-store',
      body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
      signal: options.signal,
    });
  } catch (err) {
    throw toApiError(err);
  }

  if (res.status === 401) {
    const probe = path === '/api/auth/me' || path === '/api/auth/login' || path === '/api/auth/status';
    if (!probe) {
      csrfToken = null;
      try {
        window.dispatchEvent(new Event(UNAUTHORIZED_EVENT));
      } catch {
        /* ignore */
      }
    }
  }

  let raw = '';
  try {
    raw = await res.text();
  } catch (err) {
    throw toApiError(err);
  }

  let parsed: unknown = null;
  if (raw) {
    try {
      parsed = JSON.parse(raw);
    } catch {
      parsed = null;
    }
  }

  if (!res.ok) {
    const { code, message } = parseErrorMessage(parsed, res.status, res.statusText);
    throw new ApiError(res.status, code, message);
  }

  if (parsed === null) {
    if (res.status === 204 || raw === '') return undefined as T;
    throw new ApiError(res.status, 'invalid_response', 'The server returned an unexpected, non-JSON response.');
  }
  return parsed as T;
}

/** Authenticated file download (GET). Uses the session cookie; no CSRF needed. */
export async function downloadFromApi(path: string, filename: string): Promise<void> {
  let res: Response;
  try {
    res = await fetch(path, { credentials: 'include', cache: 'no-store', headers: { Accept: '*/*' } });
  } catch (err) {
    throw toApiError(err);
  }
  if (res.status === 401) {
    csrfToken = null;
    try {
      window.dispatchEvent(new Event(UNAUTHORIZED_EVENT));
    } catch {
      /* ignore */
    }
  }
  if (!res.ok) {
    let message = defaultMessage(res.status, res.statusText);
    try {
      const j: unknown = await res.json();
      message = parseErrorMessage(j, res.status, res.statusText).message;
    } catch {
      /* keep default */
    }
    throw new ApiError(res.status, `http_${res.status}`, message);
  }
  const blob = await res.blob();
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.rel = 'noopener';
  a.hidden = true;
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 2500);
}

/** POST JSON and save the response as a JSON file (diagnostic bundles). */
export async function downloadPostJson(path: string, body: unknown, filename: string): Promise<void> {
  const data = await api<unknown>(path, { method: 'POST', body });
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.rel = 'noopener';
  a.hidden = true;
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 2500);
}

// Pure formatting and coercion helpers. Nothing here talks to the network.

export function cx(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(' ');
}

export function asArray<T = unknown>(value: unknown): T[] {
  return Array.isArray(value) ? (value as T[]) : [];
}

export function toNum(value: unknown): number | null {
  if (typeof value === 'number') return Number.isFinite(value) ? value : null;
  if (typeof value === 'string' && value.trim() !== '') {
    const n = Number(value);
    return Number.isFinite(n) ? n : null;
  }
  return null;
}

/** Best-effort string for unknown scalar data (never "[object Object]"). */
export function text(value: unknown): string {
  if (value === null || value === undefined) return '';
  if (typeof value === 'string') return value;
  if (typeof value === 'number' || typeof value === 'boolean') return String(value);
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

export function humanKey(key: string): string {
  return key.replace(/[_-]+/g, ' ').replace(/\s+/g, ' ').trim();
}

export function titleCase(value: string): string {
  return value
    .replace(/[_-]+/g, ' ')
    .replace(/\b\w/g, (c) => c.toUpperCase())
    .replace(/\s+/g, ' ')
    .trim();
}

export function initials(name: string): string {
  const parts = name.trim().split(/[\s._-]+/).filter(Boolean);
  if (parts.length === 0) return '?';
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return (parts[0][0] + parts[1][0]).toUpperCase();
}

const NUM_FMT = new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 });
const INT_FMT = new Intl.NumberFormat(undefined, { maximumFractionDigits: 0 });

export function fmtNumber(value: unknown, integer = false): string {
  const n = toNum(value);
  if (n === null) return '—';
  return integer ? INT_FMT.format(n) : NUM_FMT.format(n);
}

/** Formats a multiplier without trailing noise: 1 → "1", 1.5 → "1.5", 2.25 → "2.25". */
export function fmtMultiplier(value: unknown): string {
  const n = toNum(value);
  if (n === null) return '—';
  return String(Math.round(n * 10000) / 10000);
}

export function fmtPercent(value: unknown): string {
  const n = toNum(value);
  if (n === null) return '—';
  return `${(Math.round(n * 10) / 10).toLocaleString(undefined, { maximumFractionDigits: 1 })}%`;
}

export function fmtBytes(bytes: unknown): string {
  const n = toNum(bytes);
  if (n === null) return '—';
  if (n < 0) return `-${fmtBytes(-n)}`;
  if (n < 1024) return `${Math.round(n)} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let v = n;
  let i = -1;
  do {
    v /= 1024;
    i += 1;
  } while (v >= 1024 && i < units.length - 1);
  const digits = v >= 100 ? 0 : v >= 10 ? 1 : 2;
  return `${v.toFixed(digits)} ${units[i]}`;
}

export function fmtMemoryMb(mb: unknown): string {
  const n = toNum(mb);
  if (n === null) return '—';
  if (n >= 1024) return `${(n / 1024).toFixed(n >= 10240 ? 1 : 2)} GB`;
  return `${Math.round(n)} MB`;
}

export function fmtDuration(seconds: unknown): string {
  const n = toNum(seconds);
  if (n === null || n < 0) return '—';
  const s = Math.floor(n);
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  if (d > 0) return `${d}d ${h}h ${m}m`;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${sec}s`;
  return `${sec}s`;
}

/** Accepts epoch ms, epoch seconds, numeric strings or ISO strings. */
export function tsToMs(ts: unknown): number | null {
  if (typeof ts === 'number' && Number.isFinite(ts)) return ts < 1e11 ? ts * 1000 : ts;
  if (typeof ts === 'string') {
    const t = ts.trim();
    if (!t) return null;
    if (/^-?\d+(\.\d+)?$/.test(t)) return tsToMs(Number(t));
    const parsed = Date.parse(t);
    return Number.isNaN(parsed) ? null : parsed;
  }
  return null;
}

const DT_FMT = new Intl.DateTimeFormat(undefined, {
  day: '2-digit',
  month: 'short',
  year: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
});
const TIME_FMT = new Intl.DateTimeFormat(undefined, {
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hour12: false,
});

export function fmtDateTime(ms: unknown): string {
  const n = tsToMs(ms);
  if (n === null) return '—';
  try {
    return DT_FMT.format(new Date(n));
  } catch {
    return '—';
  }
}

export function fmtClock(ts: unknown): string {
  const n = tsToMs(ts);
  if (n === null) return '--:--:--';
  try {
    return TIME_FMT.format(new Date(n));
  } catch {
    return '--:--:--';
  }
}

export function fmtRelative(ms: unknown, now: number = Date.now()): string {
  const n = tsToMs(ms);
  if (n === null) return '—';
  const diff = n - now;
  const abs = Math.abs(diff);
  const future = (v: string) => (diff >= 0 ? `in ${v}` : `${v} ago`);
  if (abs < 45_000) return 'just now';
  const mins = Math.round(abs / 60_000);
  if (mins < 60) return future(`${mins}m`);
  const hours = Math.round(mins / 60);
  if (hours < 48) return future(`${hours}h`);
  const days = Math.round(hours / 24);
  if (days < 60) return future(`${days}d`);
  const months = Math.round(days / 30);
  if (months < 24) return future(`${months}mo`);
  return fmtDateTime(n);
}

export function fmtDate(ms: unknown): string {
  const n = tsToMs(ms);
  if (n === null) return '—';
  try {
    return new Intl.DateTimeFormat(undefined, { day: '2-digit', month: 'short', year: 'numeric' }).format(new Date(n));
  } catch {
    return '—';
  }
}

/** Compact timestamp for export filenames: 20261227-140512 */
export function fileStamp(now: number = Date.now()): string {
  const d = new Date(now);
  const p = (v: number, l = 2) => String(v).padStart(l, '0');
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}`;
}

export function shortSha(sha: unknown, length = 12): string {
  const s = text(sha);
  if (!s) return '—';
  return s.length > length ? `${s.slice(0, length)}…` : s;
}

// eslint-disable-next-line no-control-regex
const ANSI_RE = /\u001b\[[0-9;?]*[ -/]*[@-~]|\u001b\][^\u0007]*(?:\u0007|\u001b\\)/g;

export function stripAnsi(value: string): string {
  return value.replace(ANSI_RE, '');
}

export function clampInt(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  return Math.min(max, Math.max(min, Math.round(value)));
}

export function saveBlob(blob: Blob, filename: string): void {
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

export function downloadJson(data: unknown, filename: string): void {
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
  saveBlob(blob, filename);
}

/** Coerce a relative/local datetime string (datetime-local) to epoch ms. */
export function localInputToMs(value: string): number | null {
  if (!value) return null;
  const t = new Date(value).getTime();
  return Number.isFinite(t) ? t : null;
}

export function msToLocalInput(ms: number): string {
  const d = new Date(ms);
  const p = (v: number) => String(v).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
}

const TONE_OK = /^(ok|success|succeeded|pass|passed|verified|healthy|implemented|enabled|true|active|claimed|done|allowed|complete|completed)$/i;
const TONE_DANGER = /(fail|failed|error|denied|blocked|unhealthy|critical|danger|rejected|mismatch|invalid|exception|panic)/i;
const TONE_WARN = /(warn|partial|pending|degraded|timeout|skipped|retry|stale)/i;
const TONE_INFO = /(info|running|started|sent|delivered|queued|notice|created)$/i;

export type Tone = 'ok' | 'warn' | 'danger' | 'info' | 'gold' | 'muted' | 'violet';

export function heuristicTone(value: unknown): Tone {
  const s = text(value).trim();
  if (!s) return 'muted';
  if (TONE_DANGER.test(s)) return 'danger';
  if (TONE_WARN.test(s)) return 'warn';
  if (TONE_OK.test(s)) return 'ok';
  if (TONE_INFO.test(s)) return 'info';
  return 'muted';
}

export function errorText(err: unknown): string {
  if (err && typeof err === 'object' && 'message' in err && typeof (err as { message?: unknown }).message === 'string') {
    return (err as { message: string }).message;
  }
  return 'Unexpected error.';
}

export function joinList(items: string[], max = 3): string {
  if (items.length <= max) return items.join(', ');
  return `${items.slice(0, max).join(', ')} +${items.length - max} more`;
}

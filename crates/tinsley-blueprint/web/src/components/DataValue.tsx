// Renders arbitrary JSON-ish values from the API in a readable, structured way.
// Used wherever the contract leaves a field open (params, dependencies, manifest,
// compat, provenance, detail…). Never fabricates values.

import type { ReactNode } from 'react';
import { cx, fmtNumber, humanKey, text } from '../format';
import { CopyButton } from './ui';

const MAX_CHIPS = 60;
const MAX_ROWS = 100;

function primitiveString(value: unknown): string {
  if (value === null || value === undefined) return '—';
  if (typeof value === 'boolean') return value ? 'true' : 'false';
  if (typeof value === 'number') return fmtNumber(value);
  return text(value);
}

export function DataValue({ value, empty = '—' }: { value: unknown; empty?: string }): ReactNode {
  if (value === null || value === undefined || value === '') {
    return <span className="dv-empty">{empty}</span>;
  }
  if (typeof value === 'boolean') {
    return <span className={cx('pill', value ? 'pill-ok' : 'pill-muted', 'pill-static')}>{value ? 'Yes' : 'No'}</span>;
  }
  if (typeof value === 'number') {
    return <span className="mono">{fmtNumber(value)}</span>;
  }
  if (typeof value === 'string') {
    if (value === '') return <span className="dv-empty">{empty}</span>;
    return <span className="dv-string">{value}</span>;
  }

  if (Array.isArray(value)) {
    if (value.length === 0) return <span className="dv-empty">{empty}</span>;
    const allPrimitive = value.every((v) => v === null || ['string', 'number', 'boolean'].includes(typeof v));
    if (allPrimitive) {
      const shown = value.slice(0, MAX_CHIPS);
      return (
        <span className="dv-chips">
          {shown.map((v, i) => (
            <span key={i} className="chip mono">
              {primitiveString(v)}
            </span>
          ))}
          {value.length > shown.length ? <span className="dv-more">+{value.length - shown.length} more</span> : null}
        </span>
      );
    }
    const allObjects = value.every((v) => v && typeof v === 'object' && !Array.isArray(v));
    if (allObjects) {
      const rows = value.slice(0, MAX_ROWS) as Record<string, unknown>[];
      const cols: string[] = [];
      for (const row of rows) {
        for (const key of Object.keys(row)) if (!cols.includes(key)) cols.push(key);
      }
      return (
        <div className="dv-nested">
          {cols.length === 0 ? (
            <span className="dv-empty">{empty}</span>
          ) : cols.length === 1 && cols[0] === '0' ? null : (
            <div className="table-wrap dv-table">
              <table className="table table-compact">
                <thead>
                  <tr>
                    {cols.map((c) => (
                      <th key={c}>{humanKey(c)}</th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {rows.map((row, i) => (
                    <tr key={i}>
                      {cols.map((c) => (
                        <td key={c}>
                          <DataValue value={row[c]} />
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {value.length > rows.length ? <div className="dv-more">+{value.length - rows.length} more rows not shown</div> : null}
        </div>
      );
    }
    return (
      <div className="dv-list">
        {value.slice(0, MAX_ROWS).map((v, i) => (
          <div className="dv-list-item" key={i}>
            <DataValue value={v} />
          </div>
        ))}
        {value.length > MAX_ROWS ? <div className="dv-more">+{value.length - MAX_ROWS} more items not shown</div> : null}
      </div>
    );
  }

  if (typeof value === 'object') {
    const entries = Object.entries(value as Record<string, unknown>).filter(([, v]) => v !== undefined);
    if (entries.length === 0) return <span className="dv-empty">{empty}</span>;
    return (
      <dl className="dv-kv">
        {entries.map(([k, v]) => (
          <div className="dv-kv-row" key={k}>
            <dt title={k}>{humanKey(k)}</dt>
            <dd>
              <DataValue value={v} />
            </dd>
          </div>
        ))}
      </dl>
    );
  }

  return <span>{String(value)}</span>;
}

export function JsonBlock({ value, label = 'JSON' }: { value: unknown; label?: string }) {
  let body = '';
  try {
    body = JSON.stringify(value, null, 2) ?? 'null';
  } catch {
    body = String(value);
  }
  return (
    <div className="json-block-wrap">
      <div className="json-block-bar">
        <span className="eyebrow">{label}</span>
        <CopyButton value={body} label={`${label} JSON`} />
      </div>
      <pre className="json-block" tabIndex={0} aria-label={`${label} content`}>
        {body}
      </pre>
    </div>
  );
}

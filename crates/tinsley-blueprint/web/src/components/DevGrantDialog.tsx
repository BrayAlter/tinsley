import { useState } from 'react';
import { api, toApiError } from '../api';
import { DEV_CONFIRM_TOKEN, DEV_ITEM_COUNT_MAX, coerceItemId, devItemsPath, gatewayBlockReason, type GatewayState } from '../dev';
import { useAccounts } from '../hooks';
import type { Id } from '../types';
import { cx, fmtNumber, text } from '../format';
import { AccountPicker } from './AccountPicker';
import { ItemIcon } from './CatalogBits';
import { NumberField } from './NumberField';
import { Modal } from './Modal';
import { InlineAlert } from './ui';
import { useToast } from './Toast';
import { Icon } from './Icons';

export interface GrantItem {
  id: Id;
  name: string;
  count: number;
  category?: string | null;
  rarity?: number | null;
  icon_url?: string | null;
}

interface GrantResultRow {
  id: Id;
  name: string;
  count: number;
  ok: boolean;
  error?: string;
  response?: unknown;
}

/**
 * Developer Mode item grant (direct save mutation via POST /api/players/{account}/dev/items
 * with op:"add"). Requires an owner/admin session with Developer Mode, both the game gateway
 * and recorder gateway stopped, the backend confirm token "EDIT PLAYER" and an automatic
 * checkpoint by the backend. Sends one mutation per selected item.
 */
export function DevGrantDialog({
  items,
  gateway,
  gatewayUnknown,
  onClose,
  onDone,
}: {
  items: GrantItem[];
  gateway: GatewayState;
  gatewayUnknown: boolean;
  onClose: () => void;
  onDone: () => void;
}) {
  const toast = useToast();
  const { accounts, loading: accountsLoading, error: accountsError, reload: reloadAccounts } = useAccounts();
  const [selectedAccounts, setSelectedAccounts] = useState<string[]>([]);
  const [counts, setCounts] = useState<Record<string, number | null>>(() => {
    const init: Record<string, number | null> = {};
    for (const it of items) init[text(it.id)] = it.count;
    return init;
  });
  const [typed, setTyped] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [results, setResults] = useState<GrantResultRow[] | null>(null);

  const account = selectedAccounts[0] ?? '';
  const gatewayReason = gatewayBlockReason(gateway);
  const rows = items.map((it) => ({ item: it, key: text(it.id), count: counts[text(it.id)] ?? 0 }));
  const invalidRow = rows.find((r) => !Number.isInteger(r.count) || r.count < 1 || r.count > DEV_ITEM_COUNT_MAX);
  const validation = !account
    ? 'Choose the recipient account.'
    : gatewayReason
      ? gatewayReason
      : invalidRow
        ? `Quantity for ${invalidRow.item.name || `Item #${invalidRow.key}`} must be a whole number between 1 and ${fmtNumber(DEV_ITEM_COUNT_MAX, true)}.`
        : null;
  const confirmOk = typed.trim() === DEV_CONFIRM_TOKEN && !validation && !busy && results === null;

  const submit = async () => {
    if (!confirmOk) return;
    setBusy(true);
    setError(null);
    const done: GrantResultRow[] = [];
    for (const row of rows) {
      try {
        const res = await api(devItemsPath(account), {
          method: 'POST',
          body: { op: 'add', item_id: coerceItemId(row.item.id), count: row.count, confirm: DEV_CONFIRM_TOKEN },
        });
        done.push({ id: row.item.id, name: row.item.name, count: row.count, ok: true, response: res });
        setResults([...done]);
        onDone();
      } catch (err) {
        const message = toApiError(err).message;
        done.push({ id: row.item.id, name: row.item.name, count: row.count, ok: false, error: message });
        setResults([...done]);
        setError(message);
        break;
      }
    }
    const okCount = done.filter((d) => d.ok).length;
    if (okCount > 0) {
      toast.push(`${okCount} of ${rows.length} item stack${rows.length === 1 ? '' : 's'} granted to ${account}.`, okCount === rows.length ? 'ok' : 'warn', 'Direct grant');
    }
    setBusy(false);
  };

  return (
    <Modal
      open
      onClose={() => {
        if (!busy) onClose();
      }}
      dismissible={!busy}
      bodyClassName="grant-dialog-body"
      eyebrow="Developer Mode · offline grant"
      title={items.length === 1 ? `Grant ${items[0].name || `Item #${text(items[0].id)}`}` : `Grant ${items.length} item stacks`}
      size="md"
      footer={
        results !== null ? (
          <button type="button" className="btn btn-primary" onClick={onClose}>
            Close
          </button>
        ) : (
          <>
            <button type="button" className="btn" onClick={onClose} disabled={busy}>
              Cancel
            </button>
            <button type="button" className="btn btn-primary" onClick={submit} disabled={!confirmOk}>
              {busy ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="gift" size={15} />}
              {busy ? 'Granting…' : `Grant to ${account || 'player'}`}
            </button>
          </>
        )
      }
    >
      {results !== null ? (
        <div className="stack">
          <InlineAlert tone={results.every((r) => r.ok) ? 'ok' : 'warn'} title={results.every((r) => r.ok) ? 'Grant completed' : 'Grant stopped early'}>
            {results.filter((r) => r.ok).length} of {rows.length} stack{rows.length === 1 ? '' : 's'} applied to <strong className="mono">{account}</strong>.
            {results.some((r) => !r.ok) ? ' The first failing mutation is reported below; later items were not attempted.' : ' The player dossier has been refreshed.'}
          </InlineAlert>
          <ul className="grant-result-list">
            {results.map((r) => (
              <li key={text(r.id)} className={cx('grant-result', r.ok ? 'is-ok' : 'is-fail')}>
                <Icon name={r.ok ? 'check' : 'alertCircle'} size={15} />
                <span className="grow">
                  {r.name || `Item #${text(r.id)}`} <span className="mono muted-text">×{fmtNumber(r.count, true)}</span>
                  {r.error ? <span className="grant-error">{r.error}</span> : null}
                </span>
                <span className="mono muted-text">#{text(r.id)}</span>
              </li>
            ))}
          </ul>
          <p className="fine-print">Each accepted mutation creates an automatic pre-change checkpoint and an audit entry on the server.</p>
        </div>
      ) : (
        <div className="form-stack">
          <InlineAlert tone="gold" icon="shield" compact title="Automatic checkpoint + offline requirement">
            Blueprint snapshots the target save before every mutation. The recipient must be offline and <strong>both</strong> the game gateway and recorder
            gateway must be stopped; the server re-verifies both and refuses the write otherwise.
          </InlineAlert>

          {gatewayReason ? (
            <InlineAlert tone="warn" icon="alertTriangle" compact title="Gateways are running">
              {gatewayReason}
            </InlineAlert>
          ) : null}
          {!gatewayReason && gatewayUnknown ? (
            <InlineAlert tone="info" compact>
              Gateway status could not be confirmed. The server still refuses mutations while either the game gateway or recorder gateway is running.
            </InlineAlert>
          ) : null}

          <div className="dev-step">
            <div className="dev-step-head">
              <span className="dev-step-num" aria-hidden="true">1</span>
              <span className="field-label">
                Recipient account <span className="field-req" aria-hidden="true">*</span>
              </span>
            </div>
            <AccountPicker
              accounts={accounts}
              loading={accountsLoading}
              error={accountsError}
              onRetry={reloadAccounts}
              selected={selectedAccounts}
              onChange={setSelectedAccounts}
              multiple={false}
              placeholder="Search accounts…"
              ariaLabel="Choose the recipient account"
            />
          </div>

          <div className="dev-step">
            <div className="dev-step-head">
              <span className="dev-step-num" aria-hidden="true">2</span>
              <span className="field-label">Items to grant</span>
              <span className="dev-step-meta">
                {rows.length} {rows.length === 1 ? 'stack' : 'stacks'}
              </span>
            </div>
            <ul className="grant-items">
              {rows.map(({ item, key }) => (
                <li key={key} className="grant-item">
                  <ItemIcon item={{ id: item.id, name: item.name, category: item.category ?? null, rarity: item.rarity ?? null, icon_url: item.icon_url ?? null }} size="xs" />
                  <span className="grant-item-name">
                    {item.name || `Item #${key}`}
                    <span className="mono muted-text small"> #{key}</span>
                  </span>
                  <NumberField
                    size="sm"
                    value={counts[key] ?? null}
                    onChange={(v) => setCounts((prev) => ({ ...prev, [key]: v }))}
                    integer
                    min={1}
                    max={DEV_ITEM_COUNT_MAX}
                    ariaLabel={`Quantity for ${item.name || `Item #${key}`}`}
                  />
                </li>
              ))}
            </ul>
          </div>

          {validation && account && !gatewayReason ? (
            <InlineAlert tone="warn" compact>
              {validation}
            </InlineAlert>
          ) : null}
          {error ? (
            <InlineAlert tone="danger" compact title="The server rejected the change">
              {error}
            </InlineAlert>
          ) : null}

          <div className="confirm-gate dev-step-gate">
            <div className="dev-step-head">
              <span className="dev-step-num" aria-hidden="true">3</span>
              <label className="field-label" htmlFor="grant-confirm">
                Type <code className="token">EDIT PLAYER</code> to confirm
              </label>
            </div>
            <input
              id="grant-confirm"
              className="input mono"
              type="text"
              value={typed}
              onChange={(e) => setTyped(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && confirmOk) {
                  e.preventDefault();
                  void submit();
                }
              }}
              placeholder="EDIT PLAYER"
              autoComplete="off"
              autoCapitalize="characters"
              spellCheck={false}
              disabled={busy}
            />
          </div>
        </div>
      )}
    </Modal>
  );
}

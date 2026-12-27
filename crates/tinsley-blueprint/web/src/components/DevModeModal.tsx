import { useState } from 'react';
import type { FormEvent } from 'react';
import { ApiError, api, toApiError } from '../api';
import { Icon } from './Icons';
import { Modal } from './Modal';
import { Field, InlineAlert } from './ui';

/**
 * Developer Mode elevation. The backend re-checks the password before flipping the
 * per-session flag; we never store the password.
 */
export function DevModeModal({
  enable,
  onClose,
  onDone,
}: {
  enable: boolean;
  onClose: () => void;
  onDone: (developerMode: boolean) => void;
}) {
  const [password, setPassword] = useState('');
  const [show, setShow] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    if (busy) return;
    if (!password) {
      setError('Enter your password to confirm.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const res = await api<{ developer_mode: boolean }>('/api/auth/developer-mode', {
        method: 'POST',
        body: { enable, password },
      });
      onDone(Boolean(res.developer_mode));
    } catch (err) {
      setError(err instanceof ApiError ? err.message : toApiError(err).message);
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      onClose={() => {
        if (!busy) onClose();
      }}
      dismissible={!busy}
      eyebrow="Session elevation"
      title={enable ? 'Enable Developer Mode' : 'Disable Developer Mode'}
      size="sm"
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button type="submit" form="dev-mode-form" className={enable ? 'btn btn-primary' : 'btn'} disabled={busy}>
            {busy ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name={enable ? 'key' : 'lock'} size={15} />}
            {busy ? 'Verifying…' : enable ? 'Enable Developer Mode' : 'Disable Developer Mode'}
          </button>
        </>
      }
    >
      <form id="dev-mode-form" className="form-stack" onSubmit={submit}>
        {enable ? (
          <InlineAlert tone="gold" title="Elevated session" icon="shield">
            Developer Mode unlocks direct player save edits and controlled service actions for <strong>this session only</strong>. Every action still
            requires a typed confirmation, an offline target, an automatic pre-change checkpoint and is written to the audit log.
          </InlineAlert>
        ) : (
          <InlineAlert tone="info" title="Lock elevated actions">
            Direct save edits, item grants and service controls will be disabled again for this session until you re-enable Developer Mode.
          </InlineAlert>
        )}

        <Field label="Confirm your password" htmlFor="dev-mode-password" required hint="Re-checked by the server — your password is never stored by the interface.">
          <div className="input-affix">
            <input
              id="dev-mode-password"
              className="input"
              data-autofocus
              type={show ? 'text' : 'password'}
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              autoComplete="current-password"
              disabled={busy}
              required
            />
            <button type="button" className="icon-btn input-affix-btn" onClick={() => setShow((s) => !s)} aria-label={show ? 'Hide password' : 'Show password'} title={show ? 'Hide password' : 'Show password'}>
              <Icon name={show ? 'eyeOff' : 'eye'} size={16} />
            </button>
          </div>
        </Field>

        {error ? (
          <InlineAlert tone="danger" compact>
            {error}
          </InlineAlert>
        ) : null}
        <button type="submit" className="sr-only" tabIndex={-1} aria-hidden="true">
          Submit
        </button>
      </form>
    </Modal>
  );
}

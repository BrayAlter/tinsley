import { useEffect, useId, useState } from 'react';
import type { ReactNode } from 'react';
import { Icon } from './Icons';
import { Modal } from './Modal';
import { InlineAlert } from './ui';
import { cx } from '../format';

export interface ConfirmDialogProps {
  open: boolean;
  title: ReactNode;
  eyebrow?: ReactNode;
  /** 'danger' renders the confirm button as the destructive action. */
  tone?: 'default' | 'danger';
  children?: ReactNode;
  /** Exact word the operator must type (server confirm tokens: SEND, APPLY POLICY, RESTORE…). */
  confirmWord: string;
  confirmLabel: string;
  busy?: boolean;
  error?: string | null;
  /** Extra reason to render the gate disabled with an explanation (e.g. gateway running). */
  disabled?: boolean;
  disabledNote?: string;
  onCancel: () => void;
  onConfirm: () => void;
  size?: 'sm' | 'md' | 'lg';
}

/**
 * Typed-confirmation dialog. The confirm button stays disabled until the operator
 * types the exact confirm word — the same token is then sent to the API.
 */
export function ConfirmDialog({
  open,
  title,
  eyebrow,
  tone = 'default',
  children,
  confirmWord,
  confirmLabel,
  busy = false,
  error,
  disabled = false,
  disabledNote,
  onCancel,
  onConfirm,
  size = 'sm',
}: ConfirmDialogProps) {
  const [typed, setTyped] = useState('');
  const inputId = useId();

  useEffect(() => {
    if (open) setTyped('');
  }, [open, confirmWord]);

  const matches = typed.trim() === confirmWord;
  const canConfirm = matches && !busy && !disabled;

  const cancel = () => {
    if (!busy) onCancel();
  };

  return (
    <Modal
      open={open}
      onClose={cancel}
      dismissible={!busy}
      eyebrow={eyebrow}
      title={title}
      size={size}
      footer={
        <>
          <button type="button" className="btn" onClick={cancel} disabled={busy}>
            Cancel
          </button>
          <button
            type="button"
            className={cx('btn', tone === 'danger' ? 'btn-danger-solid' : 'btn-primary')}
            onClick={onConfirm}
            disabled={!canConfirm}
          >
            {busy ? <span className="spinner spinner-inline" aria-hidden="true" /> : tone === 'danger' ? <Icon name="alertTriangle" size={15} /> : <Icon name="check" size={15} />}
            {busy ? 'Working…' : confirmLabel}
          </button>
        </>
      }
    >
      <div className="confirm-body">
        {children}
        {disabled && disabledNote ? (
          <InlineAlert tone="warn" compact>
            {disabledNote}
          </InlineAlert>
        ) : null}
        {error ? (
          <InlineAlert tone="danger" compact>
            {error}
          </InlineAlert>
        ) : null}
        <div className="confirm-gate">
          <label className="field-label" htmlFor={inputId}>
            Type <code className="token">{confirmWord}</code> to confirm
          </label>
          <input
            id={inputId}
            className="input mono"
            data-autofocus
            type="text"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && canConfirm) {
                e.preventDefault();
                onConfirm();
              }
            }}
            placeholder={confirmWord}
            autoComplete="off"
            autoCapitalize="characters"
            spellCheck={false}
            disabled={busy || disabled}
          />
        </div>
      </div>
    </Modal>
  );
}

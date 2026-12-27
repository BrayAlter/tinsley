import { createContext, useCallback, useContext, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Icon } from './Icons';
import type { IconName } from './Icons';
import { cx } from '../format';

export type ToastTone = 'ok' | 'danger' | 'info' | 'warn';

interface ToastItem {
  id: number;
  tone: ToastTone;
  title?: string;
  message: string;
}

interface ToastApi {
  push: (message: string, tone?: ToastTone, title?: string) => void;
}

const ToastContext = createContext<ToastApi | null>(null);

export function useToast(): ToastApi {
  const ctx = useContext(ToastContext);
  if (!ctx) throw new Error('useToast must be used inside <ToastProvider>');
  return ctx;
}

const ICONS: Record<ToastTone, IconName> = {
  ok: 'check',
  danger: 'alertCircle',
  info: 'info',
  warn: 'alertTriangle',
};

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const seq = useRef(0);

  const dismiss = useCallback((id: number) => {
    setToasts((list) => list.filter((t) => t.id !== id));
  }, []);

  const push = useCallback(
    (message: string, tone: ToastTone = 'info', title?: string) => {
      const id = ++seq.current;
      setToasts((list) => [...list.slice(-3), { id, tone, title, message }]);
      window.setTimeout(() => dismiss(id), tone === 'danger' ? 8000 : 4800);
    },
    [dismiss],
  );

  const value = useMemo(() => ({ push }), [push]);

  return (
    <ToastContext.Provider value={value}>
      {children}
      <div className="toast-viewport" aria-live="polite" aria-atomic="false">
        {toasts.map((t) => (
          <div key={t.id} className={cx('toast', `toast-${t.tone}`)} role={t.tone === 'danger' ? 'alert' : 'status'}>
            <span className="toast-icon" aria-hidden="true">
              <Icon name={ICONS[t.tone]} size={16} />
            </span>
            <div className="toast-body">
              {t.title ? <div className="toast-title">{t.title}</div> : null}
              <div className="toast-msg">{t.message}</div>
            </div>
            <button type="button" className="icon-btn toast-close" onClick={() => dismiss(t.id)} aria-label="Dismiss notification">
              <Icon name="close" size={14} />
            </button>
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}

import { useCallback, useEffect, useId, useRef } from 'react';
import type { ReactNode, RefObject } from 'react';
import { createPortal } from 'react-dom';
import { Icon } from './Icons';
import { cx } from '../format';

const FOCUSABLE =
  'a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';

/**
 * Traps Tab focus inside `ref`, focuses the first [data-autofocus] element (or the
 * first focusable element), closes on Escape and restores focus when unmounted.
 */
export function useFocusTrap(ref: RefObject<HTMLElement | null>, onEscape?: () => void, active = true): void {
  const escapeRef = useRef(onEscape);
  escapeRef.current = onEscape;

  useEffect(() => {
    if (!active) return;
    const node = ref.current;
    if (!node) return;
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const focusTimer = window.setTimeout(() => {
      const target = node.querySelector<HTMLElement>('[data-autofocus]') ?? node.querySelector<HTMLElement>(FOCUSABLE) ?? node;
      target.focus({ preventScroll: true });
    }, 30);

    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        escapeRef.current?.();
        return;
      }
      if (e.key !== 'Tab') return;
      const items = Array.from(node.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => el.getClientRects().length > 0);
      if (items.length === 0) {
        e.preventDefault();
        node.focus();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const current = document.activeElement;
      if (e.shiftKey && (current === first || current === node)) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && current === last) {
        e.preventDefault();
        first.focus();
      }
    };

    document.addEventListener('keydown', onKey, true);
    return () => {
      window.clearTimeout(focusTimer);
      document.removeEventListener('keydown', onKey, true);
      if (previous && document.contains(previous)) previous.focus({ preventScroll: true });
    };
  }, [ref, active]);
}

let scrollLocks = 0;
function lockBodyScroll(): () => void {
  scrollLocks += 1;
  document.body.classList.add('modal-open');
  return () => {
    scrollLocks = Math.max(0, scrollLocks - 1);
    if (scrollLocks === 0) document.body.classList.remove('modal-open');
  };
}

/** Locks body scroll while `active` (reference-counted so stacked overlays compose). */
export function useBodyScrollLock(active = true): void {
  useEffect(() => {
    if (!active) return;
    return lockBodyScroll();
  }, [active]);
}

export interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: ReactNode;
  eyebrow?: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  size?: 'sm' | 'md' | 'lg' | 'xl';
  variant?: 'center' | 'drawer';
  /** When false, overlay clicks, Escape and the close button are disabled (e.g. while busy). */
  dismissible?: boolean;
  bodyClassName?: string;
}

export function Modal(props: ModalProps) {
  if (!props.open) return null;
  return <ModalInner {...props} />;
}

function ModalInner({ onClose, title, eyebrow, children, footer, size = 'md', variant = 'center', dismissible = true, bodyClassName }: ModalProps) {
  const panelRef = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const onEscape = useCallback(() => {
    if (dismissible) onClose();
  }, [dismissible, onClose]);
  useFocusTrap(panelRef, onEscape);
  useBodyScrollLock(true);

  return createPortal(
    <div
      className={cx('modal-overlay', `modal-overlay-${variant}`)}
      onMouseDown={(e) => {
        if (dismissible && e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={panelRef}
        className={cx('modal-panel', `modal-${size}`, `modal-panel-${variant}`)}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
      >
        <header className="modal-head">
          <div className="modal-head-text">
            {eyebrow ? <div className="eyebrow">{eyebrow}</div> : null}
            <h2 id={titleId} className="modal-title">
              {title}
            </h2>
          </div>
          {dismissible ? (
            <button type="button" className="icon-btn" onClick={onClose} aria-label="Close dialog">
              <Icon name="close" size={18} />
            </button>
          ) : null}
        </header>
        <div className={cx('modal-body', bodyClassName)}>{children}</div>
        {footer ? <footer className="modal-foot">{footer}</footer> : null}
      </div>
    </div>,
    document.body,
  );
}

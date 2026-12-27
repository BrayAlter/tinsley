import { useEffect, useId, useMemo, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';
import type { ApiError } from '../api';
import { cx, initials } from '../format';
import { Icon } from './Icons';

export interface AccountPickerProps {
  accounts: string[];
  loading?: boolean;
  error?: ApiError | null;
  onRetry?: () => void;
  selected: string[];
  onChange: (next: string[]) => void;
  multiple?: boolean;
  /** Allow values that are not in the account list (e.g. clone target names). */
  allowCustom?: boolean;
  validateCustom?: (value: string) => string | null;
  placeholder?: string;
  id?: string;
  ariaLabel?: string;
  emptyHint?: string;
}

/**
 * Searchable account picker. Renders selected accounts as removable chips plus a
 * filter box with a keyboard-navigable listbox of accounts from /api/mail/options.
 */
export function AccountPicker({
  accounts,
  loading = false,
  error = null,
  onRetry,
  selected,
  onChange,
  multiple = false,
  allowCustom = false,
  validateCustom,
  placeholder = 'Filter accounts…',
  id,
  ariaLabel,
  emptyHint,
}: AccountPickerProps) {
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const listId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const trimmed = query.trim();
  const lower = trimmed.toLowerCase();
  const selectedSet = useMemo(() => new Set(selected), [selected]);

  const matches = useMemo(() => {
    const pool = accounts.filter((a) => {
      if (!lower) return true;
      return a.toLowerCase().includes(lower);
    });
    // already-selected accounts stay visible in multiple mode (as pressed) so they can be toggled off
    return pool;
  }, [accounts, lower]);

  const customValue = trimmed;
  const customAlreadyListed = accounts.some((a) => a.toLowerCase() === lower);
  const customError = allowCustom && trimmed && !customAlreadyListed ? (validateCustom ? validateCustom(trimmed) : null) : null;
  const showCustom = Boolean(allowCustom && trimmed && !customAlreadyListed);
  const optionCount = matches.length + (showCustom && !customError ? 1 : 0);
  const activeIndex = Math.min(active, Math.max(0, optionCount - 1));

  useEffect(() => {
    setActive(0);
  }, [lower, accounts]);

  useEffect(() => {
    if (!listRef.current) return;
    const el = listRef.current.querySelector<HTMLElement>('[data-active="true"]');
    if (el) el.scrollIntoView({ block: 'nearest' });
  }, [activeIndex, lower]);

  const add = (account: string) => {
    if (!account) return;
    if (multiple) {
      if (!selectedSet.has(account)) onChange([...selected, account]);
    } else {
      onChange([account]);
    }
    setQuery('');
    inputRef.current?.focus();
  };

  const toggle = (account: string) => {
    if (multiple) {
      if (selectedSet.has(account)) onChange(selected.filter((a) => a !== account));
      else onChange([...selected, account]);
      inputRef.current?.focus();
    } else {
      onChange([account]);
      setQuery('');
      inputRef.current?.focus();
    }
  };

  const remove = (account: string) => {
    onChange(selected.filter((a) => a !== account));
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActive((a) => Math.min(Math.max(0, optionCount - 1), a + 1));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActive((a) => Math.max(0, a - 1));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (showCustom && activeIndex === matches.length) {
        if (!customError) add(customValue);
        return;
      }
      const acc = matches[activeIndex];
      if (!acc) return;
      if (multiple) toggle(acc);
      else add(acc);
    } else if (e.key === 'Escape') {
      setQuery('');
    }
  };

  const shown = matches.slice(0, 80);
  const hiddenCount = matches.length - shown.length;

  return (
    <div className="account-picker">
      {selected.length > 0 ? (
        <div className="selected-chips" aria-label="Selected accounts">
          {selected.map((acc) => (
            <span key={acc} className="chip chip-account">
              <span className="ap-chip-mark" aria-hidden="true">
                {initials(acc)}
              </span>
              <span className="mono">{acc}</span>
              <button type="button" className="chip-remove" onClick={() => remove(acc)} aria-label={`Remove ${acc}`}>
                <Icon name="close" size={12} />
              </button>
            </span>
          ))}
        </div>
      ) : null}

      <div className="search-input">
        <Icon name="search" size={15} />
        <input
          ref={inputRef}
          id={id}
          className="input"
          type="text"
          role="combobox"
          aria-expanded="true"
          aria-controls={listId}
          aria-autocomplete="list"
          aria-label={ariaLabel ?? (multiple ? 'Search and add accounts' : 'Choose an account')}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder={placeholder}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
        />
        {query ? (
          <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label="Clear account filter">
            <Icon name="close" size={13} />
          </button>
        ) : null}
      </div>

      <div className="ap-summary" aria-live="polite">
        {loading ? (
          <span>Loading accounts…</span>
        ) : error ? (
          <span className="picker-error">Account list unavailable</span>
        ) : (
          <>
            <span>
              <strong>{matches.length}</strong> of {accounts.length} account{accounts.length === 1 ? '' : 's'}
              {lower ? ` match “${trimmed}”` : ''}
            </span>
            {selected.length > 0 ? <span>{selected.length} selected</span> : null}
          </>
        )}
      </div>

      <div className="picker-pop picker-pop-static" id={listId} role="listbox" aria-label="Accounts" aria-multiselectable={multiple || undefined} ref={listRef}>
        {loading && accounts.length === 0 ? <div className="picker-note">Loading accounts…</div> : null}
        {error ? (
          <div className="picker-note picker-error">
            Could not load accounts: {error.message}
            {onRetry ? (
              <button type="button" className="link-btn" onClick={onRetry}>
                Retry
              </button>
            ) : null}
          </div>
        ) : null}
        {!loading && !error && matches.length === 0 && !showCustom ? (
          <div className="picker-note">{accounts.length === 0 ? emptyHint ?? 'No accounts were returned by the server.' : `No account matches “${trimmed}”.`}</div>
        ) : null}
        {!loading && !error
          ? shown.map((acc, i) => {
              const isSelected = selectedSet.has(acc);
              return (
                <button
                  key={acc}
                  type="button"
                  role="option"
                  aria-selected={multiple ? isSelected : isSelected}
                  data-active={i === activeIndex ? 'true' : undefined}
                  className={cx('picker-option', 'picker-option-account', i === activeIndex && 'is-active', isSelected && 'is-picked')}
                  onMouseEnter={() => setActive(i)}
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => toggle(acc)}
                >
                  <span className="ap-option-avatar" aria-hidden="true">
                    {initials(acc)}
                  </span>
                  <span className="picker-option-name mono">{acc}</span>
                  <span className={cx('account-mark', isSelected && 'is-on')} aria-hidden="true">
                    {isSelected ? <Icon name={multiple ? 'check' : 'diamond'} size={12} /> : null}
                  </span>
                </button>
              );
            })
          : null}
        {showCustom && !loading && !error ? (
          <button
            type="button"
            role="option"
            aria-selected={false}
            data-active={activeIndex === matches.length ? 'true' : undefined}
            className={cx('picker-option', 'picker-option-custom', activeIndex === matches.length && 'is-active')}
            disabled={Boolean(customError)}
            onMouseEnter={() => setActive(matches.length)}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => {
              if (!customError) add(customValue);
            }}
          >
            <Icon name={customError ? 'ban' : 'plus'} size={14} />
            <span className="picker-option-main">
              <span className="picker-option-name">
                {customError ? 'Not a valid value: ' : 'Use '}
                <span className="mono">{customValue}</span>
              </span>
              {customError ? <span className="picker-option-meta picker-error">{customError}</span> : <span className="picker-option-meta">Not in the account list — accepted only where custom values are allowed.</span>}
            </span>
          </button>
        ) : null}
        {hiddenCount > 0 ? <div className="picker-note">+{hiddenCount} more accounts — keep typing to narrow the list.</div> : null}
      </div>
    </div>
  );
}
